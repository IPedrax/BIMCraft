use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, Mutex};

use serde_json::json;

use super::{ENTRY_LIMIT, EVERY, Entry, Folder, PublishError, Share, SubmitError, hash, log, project as checkpoint_project, record};
use crate::central::{Batch, Central, Rejected};
use crate::engine::Session;
use crate::model::{Element, Id, Model};

#[derive(Clone, Copy)]
enum PublishReply {
    Exists,
    Lost,
    Dropped,
}

enum HeadFault {
    Torn,
    Lost,
}

type ShareHook = Box<dyn FnOnce() + Send>;

#[derive(Default)]
struct State {
    files: BTreeMap<String, Vec<u8>>,
    invisible: BTreeMap<String, usize>,
    /// Names a client takes for missing until it looks at their folder again.
    cached_as_missing: BTreeSet<String>,
    cannot_sync: bool,
    before_publish: BTreeMap<String, VecDeque<ShareHook>>,
    before_heartbeat_read: Option<ShareHook>,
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

    fn before_publish(&mut self, name: String, hook: impl FnOnce() + Send + 'static) {
        self.before_publish.entry(name).or_default().push_back(Box::new(hook));
    }
}

#[derive(Clone, Default)]
struct FakeShare(Arc<Mutex<State>>);

impl Share for FakeShare {
    fn read(&self, name: &str, limit: u64) -> Result<Option<Vec<u8>>, String> {
        if name.starts_with("live/") {
            let before = self.0.lock().unwrap().before_heartbeat_read.take();
            if let Some(before) = before {
                before();
            }
        }
        let mut state = self.0.lock().unwrap();
        state.call();
        if state.cached_as_missing.contains(name) {
            return Ok(None);
        }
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
        // Run the competitor after the caller has prepared its candidate, while the
        // slot is still empty. Release the mutex so the competitor can publish.
        let before = self.0.lock().unwrap().before_publish.get_mut(name).and_then(VecDeque::pop_front);
        if let Some(compete) = before {
            compete();
        }
        let is_log = name.starts_with("log/");
        let mut state = self.0.lock().unwrap();
        state.call();
        if state.files.contains_key(name) {
            if state.cannot_sync {
                return Err("disk error".into());
            }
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
        if is_log && let Some((reply, hidden_reads)) = state.reply.take() {
            if !matches!(reply, PublishReply::Dropped) {
                state.files.insert(name.into(), bytes.to_vec());
                state.invisible.insert(name.into(), hidden_reads);
            }
            return match reply {
                PublishReply::Exists if !state.cannot_sync => Ok(false),
                _ => Err("publication reply was lost".into()),
            };
        }
        state.files.insert(name.into(), bytes.to_vec());
        Ok(true)
    }

    fn publish_entry(&self, writer: &str, name: &str, bytes: &[u8]) -> Result<bool, PublishError> {
        {
            let mut state = self.0.lock().unwrap();
            if state.stopped_writer == Some(writer) {
                state.call();
                return Err(PublishError::Before("writer stopped before publishing".into()));
            }
        }
        self.publish(writer, name, bytes).map_err(PublishError::Uncertain)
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

    fn look_again(&self, name: &str) {
        self.0.lock().unwrap().cached_as_missing.remove(name);
    }

    fn make_durable(&self, name: &str) -> Result<(), String> {
        let state = self.0.lock().unwrap();
        if state.cannot_sync || !state.files.contains_key(name) { Err("disk error".into()) } else { Ok(()) }
    }

    fn pause(&self, _delay: std::time::Duration) {}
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
    assert_eq!(central.history(), expected.changes_since(central.floor()).unwrap());
    let replayed = Central::catch_up(model, central.history()).unwrap();
    let expected_head = expected.head();
    assert_eq!(central.head(), expected_head);
    assert_eq!(replayed, *expected_head);
}

fn check_log(state: &State, expected: &Central) {
    let files: Vec<_> = state.files.iter().filter(|(name, _)| name.starts_with("log/")).collect();
    assert_eq!(files.len() as u64, expected.version());
    assert_eq!(files.len(), expected.history().len());
    let mut previous = hash(&state.files[&checkpoint_project(0)]);
    let mut nonces = BTreeSet::new();
    for ((name, bytes), change) in files.into_iter().zip(expected.history()) {
        assert_eq!(*name, log(change.version));
        let entry = Entry::parse(bytes, change.version, Some(&previous)).unwrap();
        assert_eq!(&entry.change, change);
        assert!(nonces.insert(entry.nonce), "duplicate submission at version {}", change.version);
        previous = hash(bytes);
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

        let mut collisions = 0;
        for round in 0..12 {
            let first = pick(&mut sequence, writers.len());
            let wall = pick(&mut sequence, walls.len());
            if round >= 2 && pick(&mut sequence, 3) == 0 {
                let client = clients[first].as_mut().unwrap();
                let base = client.version();
                let author = writers[first];
                let batch = move_wall(walls[wall], 1 + pick(&mut sequence, 20) as i64);
                assert_eq!(
                    client.submit(author, base, batch.clone()).unwrap(),
                    expected.submit(author, base, batch),
                    "solo submission, seed {seed}, round {round}"
                );
                continue;
            }
            collisions += 1;
            let second = (first + 1 + pick(&mut sequence, writers.len() - 1)) % writers.len();
            let overlap = match round {
                0 => true,
                1 => false,
                _ => pick(&mut sequence, 2) == 0,
            };
            let other_wall = if overlap { wall } else { (wall + 1 + pick(&mut sequence, walls.len() - 1)) % walls.len() };
            let winning_batch = move_wall(walls[wall], 1 + pick(&mut sequence, 20) as i64);
            let competing_batch = move_wall(walls[other_wall], 1 + pick(&mut sequence, 20) as i64);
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
                state.before_publish(log(base + 1), move || {
                    let reply = winner.submit(winning_author, base, winning_batch);
                    *result.lock().unwrap() = Some((winner, reply));
                });
                let fault = if round < 2 { round } else { pick(&mut sequence, 4) };
                // In both cases the no-replace operation took effect before its reply.
                state.reply = match fault {
                    0 => Some((PublishReply::Exists, 1)),
                    1 => Some((PublishReply::Lost, 1)),
                    _ => None,
                };
                state.head_fault = match fault {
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
            if pick(&mut sequence, 2) == 0 {
                let index = pick(&mut sequence, writers.len());
                clients[index].as_mut().unwrap().refresh().unwrap();
                check_replay(&model, &expected, clients[index].as_ref().unwrap());
            }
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
        assert_eq!(
            stopped.submit(stopped_name, base, move_wall(walls[0], 91)),
            Err(SubmitError::Failed("writer stopped before publishing".into())),
            "seed {seed}"
        );
        drop(stopped);
        assert!(!share.0.lock().unwrap().files.contains_key(&log(base + 1)));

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
        check_log(&state, &expected);
        assert_eq!(state.collisions.len(), collisions, "every interleaving collided at its original slot, seed {seed}");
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
        state.before_publish(log(1), move || {
            let reply = second.submit("author-b", 0, rejected_batch);
            *result.lock().unwrap() = Some((second, reply));
        });
        let result = Arc::clone(&third_returned);
        let batch = accepted_batch.clone();
        state.before_publish(log(1), move || {
            let reply = third.submit("author-c", 0, batch);
            *result.lock().unwrap() = Some((third, reply));
        });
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
fn fake_share_waits_for_a_hidden_predecessor_when_its_successor_is_visible() {
    let (model, walls) = project();
    let share = FakeShare::default();
    let mut writer = Folder::create(share.clone(), "writer", model.clone()).unwrap();
    let mut reader = Folder::open(share.clone(), "reader").unwrap();
    writer.submit("writer", 0, move_wall(walls[0], 15)).unwrap().unwrap();
    writer.submit("writer", 1, move_wall(walls[1], 15)).unwrap().unwrap();

    share.0.lock().unwrap().invisible.insert(log(1), usize::MAX);
    assert!(share.read(&log(2), ENTRY_LIMIT).unwrap().is_some());
    assert!(reader.refresh().is_err());
    assert!(Folder::open(share.clone(), "late-reader").is_err());
    assert_eq!(reader.version(), 0);
    assert!(reader.central().history().is_empty());
    assert_eq!(*reader.central().head(), model);

    let delayed_before = {
        let mut state = share.0.lock().unwrap();
        state.invisible.insert(log(1), 2);
        state.delayed_reads
    };
    reader.refresh().unwrap();
    assert_eq!(share.0.lock().unwrap().delayed_reads, delayed_before + 2);
    check_replay(&model, writer.central(), &reader);
    let reopened = Folder::open(share.clone(), "late-reader").unwrap();
    check_replay(&model, writer.central(), &reopened);
    check_log(&share.0.lock().unwrap(), writer.central());
}

#[test]
fn fake_share_races_at_the_checkpoint_and_replays_when_it_is_incomplete() {
    let (model, walls) = project();
    let share = FakeShare::default();
    let mut first = Folder::create(share.clone(), "writer-a", model.clone()).unwrap();
    let mut expected = Central::new(model.clone()).unwrap();
    for version in 1..EVERY {
        let batch = move_wall(walls[0], 1);
        assert_eq!(first.submit("writer-a", version - 1, batch.clone()).unwrap(), expected.submit("writer-a", version - 1, batch));
    }

    let base = EVERY - 1;
    let mut checkpoint_writer = Folder::open(share.clone(), "writer-b").unwrap();
    let mut next = Folder::open(share.clone(), "writer-c").unwrap();
    let checkpoint_batch = move_wall(walls[0], 15);
    let next_batch = move_wall(walls[1], 20);
    let conflict_batch = move_wall(walls[0], 25);
    let checkpoint_reply = expected.submit("writer-b", base, checkpoint_batch.clone()).unwrap();
    let checkpoint_model = expected.head();
    let next_reply = expected.submit("writer-c", base, next_batch.clone()).unwrap();
    let conflict = expected.submit("writer-a", base, conflict_batch.clone());
    assert_eq!(checkpoint_reply.version, EVERY);
    assert_eq!(next_reply.version, EVERY + 1);
    assert_eq!(next_reply.rebased_over, [(EVERY, "writer-b".to_string())]);
    assert!(matches!(&conflict, Err(Rejected::Conflict { with, .. }) if with == &[(EVERY, "writer-b".to_string())]));

    let checkpoint_share = share.clone();
    {
        let mut state = share.0.lock().unwrap();
        state.before_publish(log(EVERY), move || {
            assert_eq!(checkpoint_writer.submit("writer-b", base, checkpoint_batch).unwrap(), Ok(checkpoint_reply));
        });
        state.before_publish(checkpoint_project(EVERY), move || {
            assert_eq!(next.submit("writer-c", base, next_batch).unwrap(), Ok(next_reply));
            let hint = Folder::read_hint(&checkpoint_share).unwrap().unwrap();
            assert_eq!((hint.version, hint.snapshot), (EVERY + 1, 0));
        });
    }
    // Both contenders prepare version EVERY. While the winner writes its checkpoint,
    // a third writer publishes the next version and advertises it in HEAD first.
    assert_eq!(first.submit("writer-a", base, conflict_batch.clone()).unwrap(), conflict);
    let hint = Folder::read_hint(&share).unwrap().unwrap();
    assert_eq!((hint.version, hint.snapshot), (EVERY, EVERY));
    check_replay(&model, &expected, &first);
    {
        let state = share.0.lock().unwrap();
        assert_eq!(state.collisions[&log(EVERY)], ["writer-a".to_string()].into_iter().collect());
        check_log(&state, &expected);
    }

    for hidden in [checkpoint_project(EVERY), record(EVERY)] {
        let delayed_before = {
            let mut state = share.0.lock().unwrap();
            assert!(state.files.contains_key(&hidden));
            state.invisible.insert(hidden.clone(), 1);
            state.delayed_reads
        };
        let fallback = Folder::open(share.clone(), "reader").unwrap();
        assert_eq!(share.0.lock().unwrap().delayed_reads, delayed_before + 1, "{hidden} was temporarily invisible");
        assert_eq!(fallback.central().floor(), 0);
        check_replay(&model, &expected, &fallback);
    }

    let mut reopened = Folder::open(share.clone(), "reader").unwrap();
    assert_eq!(reopened.central().floor(), EVERY);
    check_replay(&checkpoint_model, &expected, &reopened);
    assert_eq!(reopened.submit("writer-a", base, conflict_batch.clone()).unwrap(), conflict);
    assert_eq!(reopened.central().floor(), base);
    check_replay(&expected.model_at(base).unwrap(), &expected, &reopened);

    let mut stale = Folder::open(share.clone(), "stale-reader").unwrap();
    // Limit this reader's retained conflict history to exercise staleness at this checkpoint.
    stale.central.limits.log = 1;
    assert_eq!(stale.submit("writer-a", base, conflict_batch).unwrap(), Err(Rejected::Stale { base, floor: EVERY }));
    check_replay(&checkpoint_model, &expected, &stale);
    check_log(&share.0.lock().unwrap(), &expected);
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
    share.0.lock().unwrap().before_publish(log(2), move || {
        assert_eq!(holder.release("same name", &[guid]).unwrap(), 2);
        assert_eq!(holder.lease("same name", &[guid]).unwrap(), 3);
    });
    assert!(observer.lease_at("same name", &[guid], start + Duration::from_secs(300)).is_err());
    assert_eq!(observer.version(), 3);
    assert_eq!(observer.leases()[&guid].version, 3);
    assert!(observer.changes(0, Some(super::Kind::Break)).unwrap().is_empty());
    assert_eq!(observer.lease_at("same name", &[guid], start + Duration::from_secs(600)).unwrap(), 5);
    assert_eq!(observer.leases()[&guid].version, 5);
    assert_eq!(observer.changes(0, Some(super::Kind::Break)).unwrap().iter().map(|change| change.version).collect::<Vec<_>>(), [4]);
}

#[test]
fn fake_share_starts_grace_when_the_first_heartbeat_read_completes() {
    use std::time::{Duration, Instant};
    let (model, walls) = project();
    let guid = model.guid(walls[0]);
    let share = FakeShare::default();
    let mut holder = Folder::create(share.clone(), "holder", model).unwrap();
    let mut observer = Folder::open(share.clone(), "observer").unwrap();
    share.0.lock().unwrap().freeze_heartbeat = true;
    holder.lease("holder", &[guid]).unwrap();
    let grace = Duration::from_secs(300);
    let initial = Instant::now();
    let clock = Arc::new(Mutex::new(initial));
    let read_clock = Arc::clone(&clock);
    share.0.lock().unwrap().before_heartbeat_read = Some(Box::new(move || *read_clock.lock().unwrap() = initial + grace));

    assert!(observer.lease_with_clock("observer", &[guid], || *clock.lock().unwrap()).is_err());
    assert!(observer.lease_at("observer", &[guid], initial + grace).is_err());
    assert_eq!(observer.version(), 1);
    assert_eq!(observer.lease_at("observer", &[guid], initial + grace * 2).unwrap(), 3);
}

#[test]
fn fake_share_recovers_a_hidden_release_after_a_new_grant() {
    let (model, walls) = project();
    let guid = model.guid(walls[0]);
    let share = FakeShare::default();
    let mut holder = Folder::create(share.clone(), "holder", model).unwrap();
    assert_eq!(holder.lease("holder", &[guid]).unwrap(), 1);
    share.0.lock().unwrap().reply = Some((PublishReply::Lost, usize::MAX));
    let error = holder.release("holder", &[guid]).unwrap_err();
    let entry = Entry::parse(&share.0.lock().unwrap().files[&log(2)], 2, None).unwrap();
    assert!(error.contains(&entry.nonce));
    assert_eq!(holder.version(), 1);

    share.0.lock().unwrap().invisible.clear();
    holder.refresh().unwrap();
    assert!(holder.leases().is_empty());
    assert_eq!(holder.lease("holder", &[guid]).unwrap(), 3);
    assert!(holder.release("someone else", &[guid]).is_err());
    assert!(holder.release("holder", &[]).is_err());
    assert_eq!(holder.release("holder", &[guid, guid]).unwrap(), 2);
    assert_eq!(holder.version(), 3);
    assert_eq!(holder.leases()[&guid].version, 3);
    assert_eq!(holder.release("holder", &[guid]).unwrap(), 4);
}

#[test]
fn fake_share_retries_an_unknown_release_with_the_original_nonce() {
    let (model, walls) = project();
    let guid = model.guid(walls[0]);
    let share = FakeShare::default();
    let mut holder = Folder::create(share.clone(), "holder", model).unwrap();
    assert_eq!(holder.lease("holder", &[guid]).unwrap(), 1);
    share.0.lock().unwrap().reply = Some((PublishReply::Dropped, 0));
    let error = holder.release("holder", &[guid]).unwrap_err();
    assert!(!share.0.lock().unwrap().files.contains_key(&log(2)));

    assert_eq!(holder.release("holder", &[guid]).unwrap(), 2);
    let entry = Entry::parse(&share.0.lock().unwrap().files[&log(2)], 2, None).unwrap();
    assert!(error.contains(&entry.nonce));
    assert!(holder.leases().is_empty());
}

#[test]
fn fake_share_preserves_the_original_grant_selection_when_an_unknown_release_loses() {
    let (model, walls) = project();
    let [first, second, _] = walls.map(|wall| model.guid(wall));
    let share = FakeShare::default();
    let mut holder = Folder::create(share.clone(), "holder", model).unwrap();
    assert_eq!(holder.lease("holder", &[first]).unwrap(), 1);
    share.0.lock().unwrap().reply = Some((PublishReply::Dropped, 0));
    assert!(holder.release("holder", &[]).is_err());

    assert_eq!(holder.lease("holder", &[second]).unwrap(), 2);
    assert_eq!(holder.release("holder", &[]).unwrap(), 3);
    assert!(!holder.leases().contains_key(&first));
    assert_eq!(holder.leases()[&second].version, 2);
}

#[test]
fn fake_share_retries_an_unknown_creation_without_making_a_second_wall() {
    for refresh_first in [false, true] {
        let (model, _) = project();
        let share = FakeShare::default();
        let mut writer = Folder::create(share.clone(), "writer", model).unwrap();
        let batch = Batch::Commands(vec![("wall".into(), json!({"points":[[0,8000],[3000,8000]]}))]);
        share.0.lock().unwrap().reply = Some((PublishReply::Lost, usize::MAX));
        let Err(super::SubmitError::Unknown { version: 1, nonce }) = writer.submit("writer", 0, batch.clone()) else {
            panic!("a lost publication reply must identify the uncertain version");
        };
        let original = share.0.lock().unwrap().files[&log(1)].clone();
        let entry = super::Entry::parse(&original, 1, None).unwrap();
        assert_eq!(entry.nonce, nonce);
        assert!(writer.take_recovered().is_none());
        assert_eq!(writer.submit("writer", 0, batch.clone()), Err(super::SubmitError::Unknown { version: 1, nonce }));
        share.0.lock().unwrap().invisible.clear();
        let accepted = if refresh_first {
            writer.refresh().unwrap();
            writer.take_recovered().unwrap()
        } else {
            writer.submit("writer", 0, batch).unwrap().unwrap()
        };
        assert_eq!(accepted.version, 1);
        assert_eq!(accepted.results, entry.change.results);
        assert_eq!(accepted.touched, entry.change.touched);
        assert_eq!(writer.version(), 1);
        assert!(writer.take_recovered().is_none());
        assert!(!share.0.lock().unwrap().files.contains_key(&log(2)));
        let reopened = Folder::open(share, "reader").unwrap();
        assert_eq!(reopened.central().head(), writer.central().head());
    }
}

#[test]
fn fake_share_rechecks_edit_borrow_after_a_competing_edit() {
    let (model, [first, second, _]) = project();
    let guids = BTreeSet::from([model.guid(first), model.guid(second)]);
    let share = FakeShare::default();
    let mut editor = Folder::create(share.clone(), "editor", model).unwrap();
    let mut peer = Folder::open(share.clone(), "peer").unwrap();
    share.0.lock().unwrap().before_publish(log(1), move || {
        assert_eq!(peer.submit("peer", 0, move_wall(second, 20)).unwrap().unwrap().version, 1);
    });

    assert!(editor.lease_for_edit("editor", 0, &guids).is_err());
    editor.refresh().unwrap();
    assert_eq!(editor.version(), 1);
    assert!(editor.leases().is_empty());
    assert_eq!(editor.lease_for_edit("editor", 1, &guids).unwrap(), 2);
    assert!(guids.iter().all(|guid| editor.leases()[guid].writer == editor.writer()));
}

#[test]
fn fake_share_rechecks_borrowed_submit_after_a_competing_break() {
    use crate::central::MadeIn;
    use std::time::{Duration, Instant};

    for retry_unknown in [false, true] {
        let (model, [wall, _, _]) = project();
        let guid = model.guid(wall);
        let share = FakeShare::default();
        share.0.lock().unwrap().freeze_heartbeat = true;
        let mut editor = Folder::create(share.clone(), "editor", model).unwrap();
        let mut peer = Folder::open(share.clone(), "peer").unwrap();
        let base = editor.lease_for_edit("editor", 0, &BTreeSet::from([guid])).unwrap();
        let before = editor.central().head();
        let batch = move_wall(wall, 10);
        let first_seen = Instant::now();
        assert!(peer.lease_at("peer", &[guid], first_seen).is_err());

        if retry_unknown {
            share.0.lock().unwrap().reply = Some((PublishReply::Dropped, 0));
            assert!(matches!(editor.submit_borrowed("editor", base, MadeIn::default(), batch.clone()), Err(SubmitError::Unknown { .. })));
        }
        share.0.lock().unwrap().before_publish(log(2), move || {
            assert_eq!(peer.lease_at("peer", &[guid], first_seen + Duration::from_secs(300)).unwrap(), 3);
            assert_eq!(peer.release("peer", &[guid]).unwrap(), 4);
        });

        assert!(editor.submit_borrowed("editor", base, MadeIn::default(), batch).unwrap().is_err());
        assert_eq!(editor.version(), 4);
        assert_eq!(editor.central().head(), before);
        assert!(editor.leases().is_empty());
        assert_eq!(editor.take_breaks(), [guid]);
        assert_eq!(editor.pending_submission(), None);
    }
}

#[test]
fn fake_share_resolves_an_uncertain_first_borrow_before_reporting_release() {
    for reply in [PublishReply::Lost, PublishReply::Dropped] {
        let (model, [first, _, _]) = project();
        let guid = model.guid(first);
        let share = FakeShare::default();
        let mut editor = Folder::create(share.clone(), "editor", model).unwrap();
        let hidden = matches!(reply, PublishReply::Lost);
        share.0.lock().unwrap().reply = Some((reply, usize::MAX));
        let error = editor.lease_for_edit("editor", 0, &BTreeSet::from([guid])).unwrap_err();
        assert_eq!(editor.version(), 0);
        if hidden {
            assert!(editor.release("editor", &[]).is_err());
            share.0.lock().unwrap().invisible.clear();
        }
        assert_eq!(editor.release("editor", &[]).unwrap(), 2);
        let entry = Entry::parse(&share.0.lock().unwrap().files[&log(1)], 1, None).unwrap();
        assert!(error.contains(&entry.nonce));
        assert!(Folder::open(share, "reader").unwrap().leases().is_empty());
    }
}

#[test]
fn fake_share_finds_the_winner_that_a_client_still_takes_for_missing() {
    let (model, walls) = project();
    let share = FakeShare::default();
    let mut first = Folder::create(share.clone(), "first", model.clone()).unwrap();
    let mut second = Folder::open(share.clone(), "second").unwrap();
    first.submit("first", 0, move_wall(walls[0], 15)).unwrap().unwrap();
    {
        let mut state = share.0.lock().unwrap();
        state.files.remove("HEAD");
        state.cached_as_missing.insert(log(1));
    }
    assert_eq!(second.submit("second", 0, move_wall(walls[1], 15)).unwrap().unwrap().version, 2);
    first.refresh().unwrap();
    check_replay(&model, first.central(), &second);
}

#[test]
fn fake_share_finds_content_that_a_client_still_takes_for_missing() {
    let share = FakeShare::default();
    let name = format!("files/{}", super::content_name(b"content", "json").unwrap());
    share.publish("writer", &name, b"content").unwrap();
    share.0.lock().unwrap().cached_as_missing.insert(name.clone());
    assert_eq!(super::content::verified(&share, &name, 100, None).unwrap(), b"content");
}

#[test]
fn fake_share_confirms_an_entry_only_once_it_survives_a_power_cut() {
    let (model, walls) = project();
    let share = FakeShare::default();
    let mut writer = Folder::create(share.clone(), "writer", model).unwrap();
    {
        let mut state = share.0.lock().unwrap();
        state.reply = Some((PublishReply::Lost, 0));
        state.cannot_sync = true;
    }
    let batch = move_wall(walls[0], 15);
    assert!(matches!(writer.submit("writer", 0, batch.clone()), Err(SubmitError::Unknown { version: 1, .. })));
    // Reading the log finds the entry, but must not count it either.
    assert!(writer.refresh_log().is_err());
    assert!(writer.take_recovered().is_none());
    assert_eq!(writer.version(), 0);
    share.0.lock().unwrap().cannot_sync = false;
    assert_eq!(writer.submit("writer", 0, batch).unwrap().unwrap().version, 1);
    assert!(!share.0.lock().unwrap().files.contains_key(&log(2)));
}

#[test]
fn fake_share_confirms_a_release_only_once_it_survives_a_power_cut() {
    let (model, walls) = project();
    let guid = model.guid(walls[0]);
    let share = FakeShare::default();
    let mut writer = Folder::create(share.clone(), "writer", model).unwrap();
    writer.lease("writer", &[guid]).unwrap();
    {
        let mut state = share.0.lock().unwrap();
        state.reply = Some((PublishReply::Lost, 0));
        state.cannot_sync = true;
    }
    for _ in 0..2 {
        assert!(writer.release("writer", &[]).is_err());
        assert_eq!(writer.version(), 1);
    }
    share.0.lock().unwrap().cannot_sync = false;
    assert_eq!(writer.release("writer", &[]).unwrap(), 2);
}

#[test]
fn fake_share_confirms_a_borrow_only_once_it_survives_a_power_cut() {
    let (model, walls) = project();
    let guid = model.guid(walls[0]);
    let share = FakeShare::default();
    let mut writer = Folder::create(share.clone(), "writer", model).unwrap();
    {
        let mut state = share.0.lock().unwrap();
        state.reply = Some((PublishReply::Lost, 0));
        state.cannot_sync = true;
    }
    assert!(writer.lease("writer", &[guid]).is_err());
    // The next attempt does not see the first one until it loses the same version to it.
    share.0.lock().unwrap().cached_as_missing.insert(log(1));
    assert!(writer.lease("writer", &[guid]).is_err());
    assert_eq!(writer.version(), 0);
    share.0.lock().unwrap().cannot_sync = false;
    assert_eq!(writer.lease("writer", &[guid]).unwrap(), 1);
}

#[test]
fn fake_share_builds_only_on_an_entry_that_survives_a_power_cut() {
    let (model, walls) = project();
    let share = FakeShare::default();
    let mut first = Folder::create(share.clone(), "first", model).unwrap();
    let mut second = Folder::open(share.clone(), "second").unwrap();
    {
        let mut state = share.0.lock().unwrap();
        state.reply = Some((PublishReply::Lost, 0));
        state.cannot_sync = true;
    }
    assert!(first.submit("first", 0, move_wall(walls[0], 15)).is_err());
    drop(first);
    let batch = move_wall(walls[1], 15);
    assert!(matches!(second.submit("second", 0, batch.clone()), Err(SubmitError::Failed(_))));
    assert!(second.release("second", &[]).is_err());
    assert!(!share.0.lock().unwrap().files.contains_key(&log(2)));
    share.0.lock().unwrap().cannot_sync = false;
    assert_eq!(second.submit("second", 0, batch).unwrap().unwrap().version, 2);
}

#[test]
fn fake_share_does_not_build_on_an_entry_that_a_power_cut_took_away() {
    let (model, walls) = project();
    let share = FakeShare::default();
    let mut first = Folder::create(share.clone(), "first", model).unwrap();
    let mut second = Folder::open(share.clone(), "second").unwrap();
    first.submit("first", 0, move_wall(walls[0], 15)).unwrap().unwrap();
    second.refresh().unwrap();
    {
        let mut state = share.0.lock().unwrap();
        state.files.remove(&log(1));
        state.files.remove("HEAD");
    }
    assert!(matches!(second.submit("second", 1, move_wall(walls[1], 15)), Err(SubmitError::Failed(_))));
    assert!(!share.0.lock().unwrap().files.contains_key(&log(2)));
}

#[test]
fn fake_share_builds_on_version_zero_only_once_it_survives_a_power_cut() {
    let (model, walls) = project();
    let share = FakeShare::default();
    drop(Folder::create(share.clone(), "creator", model.clone()).unwrap());
    let mut writer = Folder::open(share.clone(), "writer").unwrap();
    share.0.lock().unwrap().cannot_sync = true;
    let batch = move_wall(walls[0], 15);
    assert!(matches!(writer.submit("writer", 0, batch.clone()), Err(SubmitError::Failed(_))));
    assert!(!share.0.lock().unwrap().files.contains_key(&log(1)));
    share.0.lock().unwrap().cannot_sync = false;
    assert_eq!(writer.submit("writer", 0, batch).unwrap().unwrap().version, 1);
    // What this writer knows to be safe isn't synced again.
    share.0.lock().unwrap().cannot_sync = true;
    assert_eq!(writer.submit("writer", 1, move_wall(walls[1], 15)).unwrap().unwrap().version, 2);

    // A creator that stopped before its sync left the project, but not its record.
    let share = FakeShare::default();
    let bytes = super::snapshot::encode(&Central::new(model.clone()).unwrap().head).unwrap();
    share.publish("first", &checkpoint_project(0), &bytes).unwrap();
    share.0.lock().unwrap().cannot_sync = true;
    assert!(Folder::create(share.clone(), "second", model.clone()).is_err());
    assert!(!share.0.lock().unwrap().files.contains_key(&record(0)));
    share.0.lock().unwrap().cannot_sync = false;
    assert_eq!(Folder::create(share, "second", model).unwrap().version(), 0);
}

#[test]
fn fake_share_knows_a_push_lost_even_if_the_winner_cannot_be_synced() {
    let (model, walls) = project();
    let share = FakeShare::default();
    let mut first = Folder::create(share.clone(), "first", model).unwrap();
    let mut second = Folder::open(share.clone(), "second").unwrap();
    let (winner, state) = (move_wall(walls[0], 15), share.clone());
    share.0.lock().unwrap().before_publish(log(1), move || {
        first.submit("first", 0, winner).unwrap().unwrap();
        state.0.lock().unwrap().cannot_sync = true;
    });
    let batch = move_wall(walls[1], 15);
    assert!(matches!(second.submit("second", 0, batch.clone()), Err(SubmitError::Failed(_))));
    assert!(second.pending_submission().is_none());
    share.0.lock().unwrap().cannot_sync = false;
    assert_eq!(second.submit("second", 0, batch).unwrap().unwrap().version, 2);
}

#[test]
fn fake_share_names_content_in_an_entry_only_once_it_survives_a_power_cut() {
    let share = FakeShare::default();
    let name = format!("files/{}", super::content_name(b"content", "json").unwrap());
    // Left by an attempt that stopped before its sync.
    share.publish("first", &name, b"content").unwrap();
    share.0.lock().unwrap().cannot_sync = true;
    assert!(super::content::publish(&share, "second", &name, b"content").is_err());
    share.0.lock().unwrap().cannot_sync = false;
    super::content::publish(&share, "second", &name, b"content").unwrap();
}
