//! Writer heartbeats and the reader's monotonic grace period for breaking a lease.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::{SMALL, Share, json, local::validate_writer, parse};

const INTERVAL: Duration = Duration::from_secs(15);
const GRACE: Duration = Duration::from_secs(5 * 60);

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Beat {
    writer: String,
    author: String,
    beat: u64,
}

impl Beat {
    fn advance(&mut self, share: &impl Share, path: &str) -> Result<(), String> {
        // Even a write whose reply was lost may be visible, so the next attempt uses a new counter.
        self.beat = self.beat.checked_add(1).ok_or("the central heartbeat counter is exhausted")?;
        share.replace(&self.writer, path, &json(self, SMALL)?)
    }
}

fn path(writer: &str) -> Result<String, String> {
    validate_writer(writer)?;
    Ok(format!("live/{writer}.json"))
}

fn read(share: &impl Share, writer: &str, path: &str) -> Result<Option<Beat>, String> {
    let Some(bytes) = share.read(path, SMALL)? else { return Ok(None) };
    let beat: Beat = parse(&bytes, "central writer heartbeat")?;
    if beat.writer != writer || beat.beat == 0 {
        return Err("the central heartbeat has a different writer or an invalid counter".into());
    }
    Ok(Some(beat))
}

/// One worker per writer, kept alive across releases for the lifetime of the folder handle.
pub(super) struct Heartbeat {
    stop: mpsc::Sender<()>,
    worker: Option<JoinHandle<()>>,
    error: Arc<Mutex<Option<String>>>,
}

impl Heartbeat {
    /// Publish the first beat before returning, so a lease can always name an observable writer.
    pub(super) fn start<S: Share + 'static>(share: S, writer: &str, author: &str) -> Result<Self, String> {
        let path = path(writer)?;
        let previous = read(&share, writer, &path)?.map_or(0, |beat| beat.beat);
        let mut beat = Beat { writer: writer.into(), author: author.into(), beat: previous };
        beat.advance(&share, &path)?;

        let (stop, inbox) = mpsc::channel();
        let error = Arc::new(Mutex::new(None));
        let status = Arc::clone(&error);
        let worker = thread::Builder::new()
            .name("central-heartbeat".into())
            .spawn(move || {
                while let Err(mpsc::RecvTimeoutError::Timeout) = inbox.recv_timeout(INTERVAL) {
                    let result = beat.advance(&share, &path);
                    let Ok(mut last) = status.lock() else { return };
                    *last = result.err();
                }
            })
            .map_err(|e| format!("cannot start the central heartbeat: {e}"))?;
        Ok(Self { stop, worker: Some(worker), error })
    }

    /// The last failed write, cleared by a later successful beat, or an unexpected worker exit.
    pub(super) fn health(&self) -> Result<(), String> {
        if self.worker.as_ref().is_none_or(JoinHandle::is_finished) {
            return Err("the central heartbeat worker stopped".into());
        }
        match self.error.lock().map_err(|_| "the central heartbeat status is unavailable")?.as_ref() {
            Some(error) => Err(format!("cannot write the central heartbeat: {error}")),
            None => Ok(()),
        }
    }
}

impl Drop for Heartbeat {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct Observation {
    beat: u64,
    /// A new grant starts its own grace period, even when the writer's counter is unchanged.
    first_seen: BTreeMap<u64, Instant>,
}

#[derive(Default)]
pub(super) struct Observations(BTreeMap<String, Observation>);

impl Observations {
    /// Sample the current heartbeat. Missing or unreadable beats discard all evidence for the writer.
    pub(super) fn expired(&mut self, share: &impl Share, writer: &str, generation: u64, now: Instant) -> Result<bool, String> {
        let sample = path(writer).and_then(|path| read(share, writer, &path));
        let Ok(Some(beat)) = sample else {
            self.0.remove(writer);
            return sample.map(|_| false);
        };
        let observation = self.0.entry(writer.to_owned()).or_insert_with(|| Observation { beat: beat.beat, first_seen: BTreeMap::new() });
        if observation.beat != beat.beat {
            observation.beat = beat.beat;
            observation.first_seen.clear();
        }
        let first = *observation.first_seen.entry(generation).or_insert(now);
        Ok(now.saturating_duration_since(first) >= GRACE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[derive(Clone, Default)]
    struct TestShare(Arc<Mutex<TestFile>>);

    #[derive(Default)]
    struct TestFile {
        bytes: Option<Vec<u8>>,
        read_error: bool,
        write_error: bool,
    }

    impl Share for TestShare {
        fn read(&self, name: &str, limit: u64) -> Result<Option<Vec<u8>>, String> {
            assert_eq!(name, "live/writer-a.json");
            assert_eq!(limit, SMALL);
            let file = self.0.lock().unwrap();
            if file.read_error { Err("cannot read".into()) } else { Ok(file.bytes.clone()) }
        }

        fn publish(&self, _writer: &str, _name: &str, _bytes: &[u8]) -> Result<bool, String> {
            panic!("a heartbeat is replaceable")
        }

        fn replace(&self, writer: &str, name: &str, bytes: &[u8]) -> Result<(), String> {
            assert_eq!(writer, "writer-a");
            assert_eq!(name, "live/writer-a.json");
            let mut file = self.0.lock().unwrap();
            if file.write_error {
                return Err("cannot write".into());
            }
            file.bytes = Some(bytes.to_vec());
            Ok(())
        }
    }

    fn set_beat(share: &TestShare, beat: u64) {
        share.0.lock().unwrap().bytes = Some(json!({"writer":"writer-a","author":"Alex","beat":beat}).to_string().into_bytes());
    }

    #[test]
    fn heartbeat_starts_synchronously_and_joins_its_worker_on_drop() {
        let share = TestShare::default();
        let heartbeat = Heartbeat::start(share.clone(), "writer-a", "Alex").unwrap();
        assert!(heartbeat.health().is_ok());
        let current = || read(&share, "writer-a", "live/writer-a.json").unwrap().unwrap();
        assert_eq!(current().author, "Alex");
        drop(heartbeat);
        assert_eq!(Arc::strong_count(&share.0), 1);

        let previous = current().beat;
        let heartbeat = Heartbeat::start(share.clone(), "writer-a", "Alex").unwrap();
        assert!(current().beat > previous, "a restarted worker must advance the existing counter");
        drop(heartbeat);
        assert_eq!(Arc::strong_count(&share.0), 1);

        share.0.lock().unwrap().write_error = true;
        assert!(Heartbeat::start(share.clone(), "writer-a", "Alex").is_err());
        assert_eq!(Arc::strong_count(&share.0), 1);
    }

    #[test]
    fn a_failed_write_does_not_reuse_the_counter() {
        let share = TestShare::default();
        let mut beat = Beat { writer: "writer-a".into(), author: "Alex".into(), beat: 0 };
        let path = "live/writer-a.json";
        beat.advance(&share, path).unwrap();
        share.0.lock().unwrap().write_error = true;
        assert!(beat.advance(&share, path).is_err());
        share.0.lock().unwrap().write_error = false;
        beat.advance(&share, path).unwrap();
        assert_eq!(read(&share, "writer-a", path).unwrap().unwrap().beat, 3);
    }

    #[test]
    fn a_frozen_beat_expires_but_an_advance_or_fresh_grant_starts_new_grace() {
        let share = TestShare::default();
        let mut watches = Observations::default();
        let now = Instant::now();
        let just_before = GRACE - Duration::from_millis(1);
        set_beat(&share, 3);
        assert!(!watches.expired(&share, "writer-a", 4, now).unwrap());
        assert!(!watches.expired(&share, "writer-a", 4, now + just_before).unwrap());
        assert!(watches.expired(&share, "writer-a", 4, now + GRACE).unwrap());

        let later = now + GRACE;
        assert!(!watches.expired(&share, "writer-a", 5, later).unwrap());
        assert!(watches.expired(&share, "writer-a", 4, later).unwrap());
        set_beat(&share, 4);
        assert!(!watches.expired(&share, "writer-a", 4, later).unwrap());
        assert!(!watches.expired(&share, "writer-a", 5, later + just_before).unwrap());
        assert!(watches.expired(&share, "writer-a", 4, later + GRACE).unwrap());
    }

    #[test]
    fn missing_invalid_and_unreadable_beats_discard_observations() {
        let share = TestShare::default();
        let mut watches = Observations::default();
        let mut now = Instant::now();
        for bytes in [None, Some(b"{".to_vec()), Some(br#"{"writer":"writer-b","author":"Alex","beat":3}"#.to_vec())] {
            set_beat(&share, 3);
            assert!(!watches.expired(&share, "writer-a", 4, now).unwrap());
            now += GRACE;
            let missing = bytes.is_none();
            share.0.lock().unwrap().bytes = bytes;
            let sampled = watches.expired(&share, "writer-a", 4, now);
            if missing {
                assert_eq!(sampled, Ok(false));
            } else {
                assert!(sampled.is_err());
            }
        }

        set_beat(&share, 3);
        assert!(!watches.expired(&share, "writer-a", 4, now).unwrap());
        now += GRACE;
        share.0.lock().unwrap().read_error = true;
        assert!(watches.expired(&share, "writer-a", 4, now).is_err());
        share.0.lock().unwrap().read_error = false;
        assert!(!watches.expired(&share, "writer-a", 4, now).unwrap());
    }
}
