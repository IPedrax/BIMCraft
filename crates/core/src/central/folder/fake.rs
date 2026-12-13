use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, Mutex};

use serde_json::json;

use super::{Folder, Share, log};
use crate::central::{Batch, Central, Rejected};
use crate::engine::Session;
use crate::model::{Element, Id, Model};

#[derive(Clone, Copy)]
enum PublishReply {
    Exists,
    Lost,
}

enum HeadFault {
    Torn,
    Lost,
}

#[derive(Default)]
struct State {
    files: BTreeMap<String, Vec<u8>>,
    invisible: BTreeMap<String, usize>,
    before_publish: VecDeque<Box<dyn FnOnce() + Send>>,
    reply: Option<(PublishReply, usize)>,
    head_fault: Option<HeadFault>,
    stopped_writer: Option<&'static str>,
    freeze_heartbeat: bool,
    calls: usize,
    collisions: BTreeMap<String, BTreeSet<String>>,
    delayed_reads: usize,
}

impl State {
    fn call(&mut self) {
        self.calls += 1;
        assert!(self.calls <= 4096, "the folder did not settle within the test's operation budget");
    }
}

#[derive(Clone, Default)]
struct FakeShare(Arc<Mutex<State>>);

impl Share for FakeShare {
    fn read(&self, name: &str, limit: u64) -> Result<Option<Vec<u8>>, String> {
        let mut state = self.0.lock().unwrap();
        state.call();
        if let Some(reads) = state.invisible.get_mut(name)
            && *reads > 0
        {
            *reads -= 1;
            state.delayed_reads += 1;
            return Ok(None);
        }
        match state.files.get(name) {
            Some(bytes) if bytes.len() as u64 > limit => Err(format!("{name} exceeds the read limit")),
            bytes => Ok(bytes.cloned()),
        }
    }

    fn publish(&self, writer: &str, name: &str, bytes: &[u8]) -> Result<bool, String> {
        let is_log = name.starts_with("log/");
        if is_log {
            // Run the competitor after the caller has prepared its candidate, while the
            // slot is still empty. Release the mutex so the competitor can publish.
            let before = self.0.lock().unwrap().before_publish.pop_front();
            if let Some(compete) = before {
                compete();
            }
        }
        let mut state = self.0.lock().unwrap();
        state.call();
        if is_log && state.stopped_writer == Some(writer) {
            return Err("writer stopped before publishing".into());
        }
        if state.files.contains_key(name) {
            if is_log {
                let writers = state.collisions.entry(name.into()).or_default();
                let first = writers.is_empty();
                writers.insert(writer.into());
                if first {
                    let reads = state.invisible.entry(name.into()).or_default();
                    *reads = (*reads).max(1);
                }
            }
            return Ok(false);
        }
        state.files.insert(name.into(), bytes.to_vec());
        if is_log && let Some((reply, hidden_reads)) = state.reply.take() {
            state.invisible.insert(name.into(), hidden_reads);
            return match reply {
                PublishReply::Exists => Ok(false),
                PublishReply::Lost => Err("publication reply was lost".into()),
            };
        }
        Ok(true)
    }

    fn replace(&self, _writer: &str, name: &str, bytes: &[u8]) -> Result<(), String> {
        let mut state = self.0.lock().unwrap();
        state.call();
        if name.starts_with("live/") && state.freeze_heartbeat && state.files.contains_key(name) {
            return Ok(());
        }
        if name == "HEAD" {
            match state.head_fault.take() {
                Some(HeadFault::Torn) => {
                    state.files.insert(name.into(), b"{".to_vec());
                    return Ok(());
                }
                Some(HeadFault::Lost) => return Err("HEAD was left at its old version".into()),
                None => {}
            }
        }
        state.files.insert(name.into(), bytes.to_vec());
        Ok(())
    }
}

fn project() -> (Model, [Id; 3]) {
    let mut session = Session::new();
    let walls = [1000, 4000, 7000].map(|y| {
        let id = session.model.next_id;
        session.execute("wall", &json!({"points": [[0, y], [6000, y]]})).unwrap();
        id
    });
    ((*session.model).clone(), walls)
}

fn move_wall(id: Id, by: i64) -> Batch {
    Batch::Commands(vec![("move".into(), json!({"ids": [id], "by": [0, by]}))])
}

fn pick(seed: &mut u64, limit: usize) -> usize {
    *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
    ((*seed >> 32) % limit as u64) as usize
}

fn check_replay(model: &Model, expected: &Central, actual: &Folder<FakeShare>) {
    let central = actual.central();
    assert_eq!(actual.version(), expected.version());
    assert_eq!(central.history(), expected.history());
    let replayed = Central::catch_up(model, central.history()).unwrap();
    let head = central.head();
    let expected_head = expected.head();
    for model in [head.as_ref(), &replayed] {
        assert_eq!(model.diff(&expected_head), Default::default());
        assert_eq!(model.next_id, expected_head.next_id);
    }
}

#[test]
fn fake_share_preserves_one_contiguous_log_across_interleavings() {
    const WRITERS: [&str; 3] = ["writer-a", "writer-b", "writer-c"];
    let (model, walls) = project();
    for seed in 1..=6 {
        let mut sequence = seed;
        let writers = &WRITERS[..2 + seed as usize % 2];
        let share = FakeShare::default();
        let mut expected = Central::new(model.clone()).unwrap();
        let first = Folder::create(share.clone(), writers[0], model.clone()).unwrap();
        let mut clients: Vec<_> =
            std::iter::once(Some(first)).chain(writers[1..].iter().map(|&name| Some(Folder::open(share.clone(), name).unwrap()))).collect();

        for round in 0..4 {
            let first = pick(&mut sequence, writers.len());
            let second = (first + 1 + pick(&mut sequence, writers.len() - 1)) % writers.len();
            let wall = pick(&mut sequence, walls.len());
            let overlap = match round {
                0 => true,
                1 => false,
                _ => pick(&mut sequence, 2) == 0,
            };
            let other_wall = if overlap { wall } else { (wall + 1 + pick(&mut sequence, walls.len() - 1)) % walls.len() };
            let winning_batch = move_wall(walls[wall], 10 + 3 * round);
            let competing_batch = move_wall(walls[other_wall], 11 + 3 * round);
            let base = expected.version();
            let winning_author = writers[second];
            let competing_author = writers[first];
            let winning = expected.submit(winning_author, base, winning_batch.clone());
            let competing = expected.submit(competing_author, base, competing_batch.clone());
            assert!(winning.is_ok());
            assert_eq!(competing.is_err(), overlap);

            let mut winner = clients[second].take().unwrap();
            let returned = Arc::new(Mutex::new(None));
            let result = Arc::clone(&returned);
            {
                let mut state = share.0.lock().unwrap();
                state.before_publish.push_back(Box::new(move || {
                    let reply = winner.submit(winning_author, base, winning_batch);
                    *result.lock().unwrap() = Some((winner, reply));
                }));
                // In both cases the no-replace operation took effect before its reply.
                state.reply = match round {
                    0 => Some((PublishReply::Exists, 1)),
                    1 => Some((PublishReply::Lost, 1)),
                    _ => None,
                };
                state.head_fault = match round {
                    0 => Some(HeadFault::Torn),
                    1 => Some(HeadFault::Lost),
                    _ => None,
                };
            }
            let actual = clients[first].as_mut().unwrap().submit(competing_author, base, competing_batch);
            let (winner, reply) = returned.lock().unwrap().take().expect("the competing writer never reached publication");
            clients[second] = Some(winner);
            assert_eq!(reply, Ok(winning), "winner, seed {seed}, round {round}");
            assert_eq!(actual, Ok(competing), "contender, seed {seed}, round {round}");

            let reopened = Folder::open(share.clone(), "reader").unwrap();
            check_replay(&model, &expected, &reopened);
        }
        for client in clients.iter_mut().flatten() {
            client.refresh().unwrap();
            check_replay(&model, &expected, client);
        }

        // A stopped writer leaves the next slot available. A replacement writer can publish
        // there and leave before updating HEAD; the others still find that entry on refresh.
        let stopped_name = writers[0];
        let mut stopped = clients[0].take().unwrap();
        let base = expected.version();
        share.0.lock().unwrap().stopped_writer = Some(stopped_name);
        assert!(stopped.submit(stopped_name, base, move_wall(walls[0], 91)).is_err(), "seed {seed}");
        drop(stopped);
        assert!(!share.0.lock().unwrap().files.contains_key(&format!("log/{:020}.json", base + 1)));

        let mut last_writer = clients[1].take().unwrap();
        let last_name = writers[1];
        let last_batch = move_wall(walls[0], 92);
        share.0.lock().unwrap().head_fault = Some(HeadFault::Lost);
        let actual = last_writer.submit(last_name, base, last_batch.clone());
        assert_eq!(actual, Ok(expected.submit(last_name, base, last_batch)), "seed {seed}");
        drop(last_writer);

        for mut client in clients.into_iter().flatten() {
            client.refresh().unwrap();
            check_replay(&model, &expected, &client);
        }
        let reopened = Folder::open(share.clone(), "reader").unwrap();
        check_replay(&model, &expected, &reopened);
        let state = share.0.lock().unwrap();
        let log: Vec<_> = state.files.keys().filter(|name| name.starts_with("log/")).cloned().collect();
        let versions: Vec<_> = (1..=expected.version()).map(|v| format!("log/{v:020}.json")).collect();
        assert_eq!(log, versions, "seed {seed}");
        assert_eq!(state.collisions.len(), 4, "every interleaving collided at its original slot, seed {seed}");
        assert!(state.delayed_reads >= state.collisions.len() + 2, "one delay per collision and ambiguous reply, seed {seed}");
    }
}

#[test]
fn fake_share_three_writers_race_for_one_version_and_replay_the_winning_guid() {
    let (model, walls) = project();
    let share = FakeShare::default();
    let mut first = Folder::create(share.clone(), "writer-a", model.clone()).unwrap();
    let mut second = Folder::open(share.clone(), "writer-b").unwrap();
    let mut third = Folder::open(share.clone(), "writer-c").unwrap();
    let accepted_batch = Batch::Script(
        r##"material {"name": "Race stone", "color": "#c8beaa", "density": 2123.456789012345}
@wall = wall {"points": [[0, 10000], [6000, 10000]]}
move {"ids": ["@wall.ids.0"], "by": [0, 25]}"##
            .into(),
    );
    let rejected_batch = Batch::Commands(vec![
        ("material".into(), json!({"name": "Race stone", "color": "#a03c28", "density": 1900.0})),
        ("wall".into(), json!({"points": [[0, 20000], [6000, 20000]]})),
    ]);
    let rebased_batch = move_wall(walls[0], 15);
    let second_returned = Arc::new(Mutex::new(None));
    let third_returned = Arc::new(Mutex::new(None));
    {
        let mut state = share.0.lock().unwrap();
        let result = Arc::clone(&second_returned);
        state.before_publish.push_back(Box::new(move || {
            let reply = second.submit("author-b", 0, rejected_batch);
            *result.lock().unwrap() = Some((second, reply));
        }));
        let result = Arc::clone(&third_returned);
        let batch = accepted_batch.clone();
        state.before_publish.push_back(Box::new(move || {
            let reply = third.submit("author-c", 0, batch);
            *result.lock().unwrap() = Some((third, reply));
        }));
    }

    // Both queued writers run just before their caller attempts publication. All three have
    // prepared version 1 by the time the innermost writer gets the slot.
    let rebased = first.submit("author-a", 0, rebased_batch.clone()).unwrap().unwrap();
    let (mut second, rejected) = second_returned.lock().unwrap().take().unwrap();
    let (mut third, accepted) = third_returned.lock().unwrap().take().unwrap();
    let accepted = accepted.unwrap().unwrap();
    let Err(Rejected::Conflict { with, guids, settings }) = rejected.unwrap() else {
        panic!("the competing material change must conflict");
    };
    assert_eq!(with, [(1, "author-c".to_string())]);
    assert!(guids.is_empty());
    assert!(settings.contains("materials/Race stone"));
    assert_eq!(accepted.version, 1);
    assert!(accepted.settings.contains("materials/Race stone"));
    assert_eq!(rebased.version, 2);
    assert_eq!(rebased.rebased_over, [(1, "author-c".to_string())]);

    let created = accepted.results[1]["ids"][0].as_u64().unwrap();
    assert_eq!(created, model.next_id);
    let guid = third.central().head().elements.guid(created).unwrap();
    assert_eq!(accepted.touched, [guid].into_iter().collect());
    let history = first.central().history();
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].batch.as_ref(), Some(&accepted_batch));
    assert_eq!(history[0].results, accepted.results);
    assert_eq!(history[1].batch.as_ref(), Some(&rebased_batch));

    second.refresh().unwrap();
    third.refresh().unwrap();
    let reopened = Folder::open(share.clone(), "reader").unwrap();
    for client in [&second, &third, &reopened] {
        check_replay(&model, first.central(), client);
        let head = client.central().head();
        assert_eq!(head.elements.guid(created), Some(guid));
        assert_eq!(head.next_id, model.next_id + 1, "the rejected batch created no wall");
        assert!(matches!(head.elements.get(created), Some(Element::Wall(w)) if w.start.1 == 10025.0));
        assert_eq!(head.materials["Race stone"].density, 2123.456789012345);
    }
    let state = share.0.lock().unwrap();
    assert_eq!(state.collisions[&log(1)], ["writer-a".to_string(), "writer-b".to_string()].into_iter().collect());
    assert!(!state.files.contains_key(&log(3)));
}

#[test]
fn fake_share_checks_a_log_entry_that_head_advertises_before_it_is_visible() {
    let (model, walls) = project();
    let share = FakeShare::default();
    let mut writer = Folder::create(share.clone(), "writer", model.clone()).unwrap();
    let mut reader = Folder::open(share.clone(), "reader").unwrap();
    writer.submit("writer", 0, move_wall(walls[0], 15)).unwrap().unwrap();

    share.0.lock().unwrap().invisible.insert(log(1), usize::MAX);
    assert!(reader.refresh().is_err());
    assert!(Folder::open(share.clone(), "late-reader").is_err());
    assert_eq!(reader.version(), 0);
    assert!(reader.central().history().is_empty());

    let delayed_before = {
        let mut state = share.0.lock().unwrap();
        state.invisible.insert(log(1), 2);
        state.delayed_reads
    };
    reader.refresh().unwrap();
    assert_eq!(share.0.lock().unwrap().delayed_reads, delayed_before + 2);
    check_replay(&model, writer.central(), &reader);
    let reopened = Folder::open(share, "late-reader").unwrap();
    check_replay(&model, writer.central(), &reopened);
}

#[test]
fn fake_share_recovers_a_published_batch_after_an_unknown_outcome() {
    let (model, walls) = project();
    let share = FakeShare::default();
    let mut writer = Folder::create(share.clone(), "writer", model.clone()).unwrap();
    let batch = move_wall(walls[0], 30);
    share.0.lock().unwrap().reply = Some((PublishReply::Lost, usize::MAX));
    let reply = writer.submit("writer", 0, batch.clone());
    assert!(reply.is_err(), "an unreadable publication has an unknown outcome: {reply:?}");
    drop(writer);

    share.0.lock().unwrap().invisible.clear();
    let reopened = Folder::open(share, "reader").unwrap();
    let mut expected = Central::new(model.clone()).unwrap();
    expected.submit("writer", 0, batch).unwrap();
    check_replay(&model, &expected, &reopened);
}

#[test]
fn fake_share_rechecks_a_break_that_raced_a_new_grant() {
    use std::time::{Duration, Instant};
    let (model, walls) = project();
    let guid = model.guid(walls[0]);
    let share = FakeShare::default();
    let mut holder = Folder::create(share.clone(), "holder", model).unwrap();
    let mut observer = Folder::open(share.clone(), "observer").unwrap();
    // Let the first heartbeat create the file, then keep every later counter frozen.
    share.0.lock().unwrap().freeze_heartbeat = true;
    assert_eq!(holder.lease("same name", &[guid]).unwrap(), 1);
    let start = Instant::now();
    assert!(observer.lease_at("same name", &[guid], start).is_err());
    // The old holder releases and re-leases exactly as the observer would break
    // v1. The observer must start a fresh grace period for v3.
    share.0.lock().unwrap().before_publish.push_back(Box::new(move || {
        assert_eq!(holder.release("same name", &[guid]).unwrap(), 2);
        assert_eq!(holder.lease("same name", &[guid]).unwrap(), 3);
    }));
    assert!(observer.lease_at("same name", &[guid], start + Duration::from_secs(300)).is_err());
    assert_eq!(observer.version(), 3);
    assert_eq!(observer.leases()[&guid].version, 3);
    assert!(observer.changes(0, Some(super::Kind::Break)).unwrap().is_empty());
    assert_eq!(observer.lease_at("same name", &[guid], start + Duration::from_secs(600)).unwrap(), 5);
    assert_eq!(observer.leases()[&guid].version, 5);
    assert_eq!(observer.changes(0, Some(super::Kind::Break)).unwrap().iter().map(|change| change.version).collect::<Vec<_>>(), [4]);
}
