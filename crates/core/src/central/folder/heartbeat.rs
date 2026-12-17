//! Writer heartbeats and the reader's monotonic grace period for breaking a lease.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::{SMALL, Share, json, local::validate_writer, parse};

const INTERVAL: Duration = Duration::from_secs(15);
const MAX_SILENCE: Duration = Duration::from_secs(45);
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sample {
    Missing,
    Invalid,
    WrongWriter,
    Counter(u64),
}

impl Sample {
    fn read(share: &impl Share, writer: &str, path: &str) -> Result<Self, String> {
        let Some(bytes) = share.read_heartbeat(path)? else { return Ok(Self::Missing) };
        Ok(match parse::<Beat>(&bytes, "central writer heartbeat") {
            Ok(beat) if beat.writer != writer => Self::WrongWriter,
            Ok(beat) if beat.beat != 0 => Self::Counter(beat.beat),
            _ => Self::Invalid,
        })
    }
}

struct Status {
    author: String,
    error: Option<String>,
    last_success: Instant,
}

/// One worker per writer, kept alive across releases for the lifetime of the folder handle.
pub(super) struct Heartbeat {
    _stop: mpsc::Sender<()>,
    worker: JoinHandle<()>,
    status: Arc<Mutex<Status>>,
}

impl Heartbeat {
    /// Publish the first beat before returning, so a lease can always name an observable writer.
    pub(super) fn start<S: Share + 'static>(share: S, writer: &str, author: &str) -> Result<Self, String> {
        Self::start_with_interval(share, writer, author, INTERVAL)
    }

    fn start_with_interval<S: Share + 'static>(share: S, writer: &str, author: &str, interval: Duration) -> Result<Self, String> {
        let path = path(writer)?;
        let previous = match Sample::read(&share, writer, &path)? {
            Sample::Counter(counter) => counter,
            _ => 0,
        };
        let mut beat = Beat { writer: writer.into(), author: author.into(), beat: previous };
        beat.advance(&share, &path)?;

        let (stop, inbox) = mpsc::channel();
        let status = Arc::new(Mutex::new(Status { author: author.into(), error: None, last_success: Instant::now() }));
        let state = Arc::clone(&status);
        let worker = thread::Builder::new()
            .name("central-heartbeat".into())
            .spawn(move || {
                while let Err(mpsc::RecvTimeoutError::Timeout) = inbox.recv_timeout(interval) {
                    let Ok(current) = state.lock() else { return };
                    beat.author.clone_from(&current.author);
                    drop(current);
                    let result = beat.advance(&share, &path);
                    let Ok(mut status) = state.lock() else { return };
                    if result.is_ok() {
                        status.last_success = Instant::now();
                    }
                    status.error = result.err();
                }
            })
            .map_err(|e| format!("cannot start the central heartbeat: {e}"))?;
        // Dropping the sender stops the worker after any in-flight write. Dropping
        // its handle detaches it because a mounted share can block inside a write indefinitely.
        Ok(Self { _stop: stop, worker, status })
    }

    pub(super) fn is_running(&self) -> bool {
        !self.worker.is_finished()
    }

    /// Use the current holder name on subsequent beats.
    pub(super) fn update_author(&self, author: &str) -> Result<(), String> {
        let mut status = self.status.lock().map_err(|_| "the central heartbeat status is unavailable")?;
        if status.author != author {
            status.author = author.into();
        }
        Ok(())
    }

    /// Report a failed or overdue write, or an unexpected worker exit.
    pub(super) fn health(&self) -> Result<(), String> {
        self.health_at(Instant::now())
    }

    fn health_at(&self, now: Instant) -> Result<(), String> {
        if !self.is_running() {
            return Err("the central heartbeat worker stopped".into());
        }
        let status = self.status.lock().map_err(|_| "the central heartbeat status is unavailable")?;
        match status.error.as_ref() {
            Some(error) => Err(format!("cannot write the central heartbeat: {error}")),
            None if now.saturating_duration_since(status.last_success) >= MAX_SILENCE => {
                Err("the central heartbeat renewal is overdue".into())
            }
            None => Ok(()),
        }
    }
}

struct Observation {
    sample: Sample,
    /// A new grant starts its own grace period, even when the writer's counter is unchanged.
    first_seen: BTreeMap<u64, Instant>,
}

#[derive(Default)]
pub(super) struct Observations(BTreeMap<String, Observation>);

impl Observations {
    /// Invalid or absent beats have their own grace period. Read failures discard the writer's observations.
    pub(super) fn expired(
        &mut self,
        share: &impl Share,
        writer: &str,
        generation: u64,
        now: impl FnOnce() -> Instant,
    ) -> Result<bool, String> {
        let sample = match Sample::read(share, writer, &path(writer)?) {
            Ok(sample) => sample,
            Err(error) => {
                self.0.remove(writer);
                return Err(error);
            }
        };
        // A slow share read cannot establish that its sample was visible before the read returned.
        let now = now();
        let observation = self.0.entry(writer.to_owned()).or_insert_with(|| Observation { sample, first_seen: BTreeMap::new() });
        if observation.sample != sample {
            observation.sample = sample;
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

    const TEST_INTERVAL: Duration = Duration::from_millis(5);
    const TEST_TIMEOUT: Duration = Duration::from_secs(5);

    #[derive(Clone, Default)]
    struct TestShare(Arc<Mutex<TestFile>>);

    #[derive(Default)]
    struct TestFile {
        bytes: Option<Vec<u8>>,
        read_error: bool,
        write_error: bool,
        before_write: Option<Box<dyn FnOnce() + Send>>,
    }

    impl Share for TestShare {
        fn read(&self, name: &str, limit: u64) -> Result<Option<Vec<u8>>, String> {
            assert_eq!(limit, SMALL);
            if name == "live/writer-b.json" {
                return Ok(None);
            }
            assert_eq!(name, "live/writer-a.json");
            let file = self.0.lock().unwrap();
            if file.read_error { Err("cannot read".into()) } else { Ok(file.bytes.clone()) }
        }

        fn publish(&self, _writer: &str, _name: &str, _bytes: &[u8]) -> Result<bool, String> {
            panic!("a heartbeat is replaceable")
        }

        fn replace(&self, writer: &str, name: &str, bytes: &[u8]) -> Result<(), String> {
            assert_eq!(writer, "writer-a");
            assert_eq!(name, "live/writer-a.json");
            let before_write = self.0.lock().unwrap().before_write.take();
            if let Some(before_write) = before_write {
                before_write();
            }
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

    fn current_beat(share: &TestShare) -> Beat {
        let bytes = share.read_heartbeat("live/writer-a.json").unwrap().unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    fn wait_until(mut ready: impl FnMut() -> bool) {
        let deadline = Instant::now() + TEST_TIMEOUT;
        while !ready() {
            assert!(Instant::now() < deadline, "timed out waiting for the heartbeat worker");
            thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn heartbeat_starts_synchronously_and_resumes_the_existing_counter() {
        let share = TestShare::default();
        let heartbeat = Heartbeat::start(share.clone(), "writer-a", "Alex").unwrap();
        assert!(heartbeat.health().is_ok());
        assert_eq!(current_beat(&share).author, "Alex");
        let previous = current_beat(&share).beat;
        drop(heartbeat);
        wait_until(|| Arc::strong_count(&share.0) == 1);

        let heartbeat = Heartbeat::start(share.clone(), "writer-a", "Alex").unwrap();
        assert!(current_beat(&share).beat > previous, "a restarted worker must advance the existing counter");
        drop(heartbeat);
        wait_until(|| Arc::strong_count(&share.0) == 1);

        share.0.lock().unwrap().write_error = true;
        assert!(Heartbeat::start(share.clone(), "writer-a", "Alex").is_err());
        assert_eq!(Arc::strong_count(&share.0), 1);
    }

    #[test]
    fn heartbeat_reports_write_failures_and_publishes_the_latest_author_on_recovery() {
        let share = TestShare::default();
        let heartbeat = Heartbeat::start_with_interval(share.clone(), "writer-a", "Alex", TEST_INTERVAL).unwrap();
        share.0.lock().unwrap().write_error = true;
        wait_until(|| matches!(heartbeat.health(), Err(error) if error == "cannot write the central heartbeat: cannot write"));
        assert!(heartbeat.is_running());
        heartbeat.update_author("Sam").unwrap();
        share.0.lock().unwrap().write_error = false;
        wait_until(|| current_beat(&share).author == "Sam" && heartbeat.health().is_ok());
    }

    #[test]
    fn a_stopped_worker_is_detectable_and_can_be_restarted() {
        let share = TestShare::default();
        let heartbeat = Heartbeat::start_with_interval(share.clone(), "writer-a", "Alex", TEST_INTERVAL).unwrap();
        share.0.lock().unwrap().before_write = Some(Box::new(|| panic!("heartbeat worker stopped during a write")));
        wait_until(|| !heartbeat.is_running());
        assert_eq!(heartbeat.health(), Err("the central heartbeat worker stopped".into()));

        let previous = current_beat(&share).beat;
        drop(heartbeat);
        let replacement = Heartbeat::start(share.clone(), "writer-a", "Sam").unwrap();
        assert!(replacement.health().is_ok());
        assert_eq!(current_beat(&share).beat, previous + 1);
        assert_eq!(current_beat(&share).author, "Sam");
    }

    #[test]
    fn a_blocked_write_becomes_unhealthy_and_does_not_delay_drop() {
        let share = TestShare::default();
        let heartbeat = Heartbeat::start_with_interval(share.clone(), "writer-a", "Alex", TEST_INTERVAL).unwrap();
        let (entered, writing) = mpsc::channel();
        let (resume, blocked) = mpsc::channel();
        share.0.lock().unwrap().before_write = Some(Box::new(move || {
            entered.send(()).unwrap();
            blocked.recv().unwrap();
        }));
        writing.recv_timeout(TEST_TIMEOUT).unwrap();
        let last_success = heartbeat.status.lock().unwrap().last_success;
        assert!(heartbeat.health_at(last_success + MAX_SILENCE - Duration::from_millis(1)).is_ok());
        assert!(heartbeat.health_at(last_success + MAX_SILENCE).unwrap_err().contains("overdue"));

        let (finished, dropped) = mpsc::channel();
        let dropper = thread::spawn(move || {
            drop(heartbeat);
            finished.send(()).unwrap();
        });
        let result = dropped.recv_timeout(TEST_TIMEOUT);
        resume.send(()).unwrap();
        dropper.join().unwrap();
        result.unwrap();
        wait_until(|| Arc::strong_count(&share.0) == 1);
    }

    #[test]
    fn starting_a_heartbeat_repairs_corrupted_files() {
        let share = TestShare::default();
        let zero_counter = br#"{"writer":"writer-a","author":"Alex","beat":0}"#;
        let wrong_writer = br#"{"writer":"writer-b","author":"Alex","beat":100}"#;
        for bytes in [b"{".as_slice(), zero_counter, wrong_writer] {
            share.0.lock().unwrap().bytes = Some(bytes.to_vec());
            let heartbeat = Heartbeat::start(share.clone(), "writer-a", "Alex").unwrap();
            assert!(heartbeat.health().is_ok());
            assert_eq!(current_beat(&share).writer, "writer-a");
            assert_eq!(current_beat(&share).beat, 1);
        }
        share.0.lock().unwrap().read_error = true;
        assert!(Heartbeat::start(share.clone(), "writer-a", "Alex").is_err());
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
        assert_eq!(current_beat(&share).beat, 3);
    }

    #[test]
    fn a_frozen_beat_expires_but_an_advance_or_fresh_grant_starts_new_grace() {
        let share = TestShare::default();
        let mut watches = Observations::default();
        let now = Instant::now();
        let just_before = GRACE - Duration::from_millis(1);
        set_beat(&share, 3);
        assert!(!watches.expired(&share, "writer-a", 4, || now).unwrap());
        assert!(!watches.expired(&share, "writer-a", 4, || now + just_before).unwrap());
        assert!(watches.expired(&share, "writer-a", 4, || now + GRACE).unwrap());

        let later = now + GRACE;
        assert!(!watches.expired(&share, "writer-a", 5, || later).unwrap());
        assert!(watches.expired(&share, "writer-a", 4, || later).unwrap());
        set_beat(&share, 4);
        assert!(!watches.expired(&share, "writer-a", 4, || later).unwrap());
        assert!(!watches.expired(&share, "writer-a", 5, || later + just_before).unwrap());
        assert!(watches.expired(&share, "writer-a", 4, || later + GRACE).unwrap());
    }

    #[test]
    fn missing_invalid_and_wrong_writer_beats_each_start_their_own_grace() {
        let share = TestShare::default();
        let mut watches = Observations::default();
        let mut now = Instant::now();
        set_beat(&share, 3);
        assert!(!watches.expired(&share, "writer-a", 4, || now).unwrap());
        now += GRACE;
        assert!(watches.expired(&share, "writer-a", 4, || now).unwrap());

        for bytes in [None, Some(b"{".to_vec()), Some(br#"{"writer":"writer-b","author":"Alex","beat":3}"#.to_vec())] {
            share.0.lock().unwrap().bytes = bytes;
            assert!(!watches.expired(&share, "writer-a", 4, || now).unwrap());
            assert!(!watches.expired(&share, "writer-a", 4, || now + GRACE - Duration::from_millis(1)).unwrap());
            now += GRACE;
            assert!(watches.expired(&share, "writer-a", 4, || now).unwrap());
        }
    }

    #[test]
    fn a_read_error_discards_observations_only_for_the_affected_writer() {
        let share = TestShare::default();
        let mut watches = Observations::default();
        let start = Instant::now();
        set_beat(&share, 3);
        assert!(!watches.expired(&share, "writer-a", 4, || start).unwrap());
        assert!(!watches.expired(&share, "writer-b", 5, || start).unwrap());
        let now = start + GRACE;
        share.0.lock().unwrap().read_error = true;
        assert!(watches.expired(&share, "writer-a", 4, || now).is_err());
        assert!(watches.expired(&share, "writer-b", 5, || now).unwrap());
        share.0.lock().unwrap().read_error = false;
        assert!(!watches.expired(&share, "writer-a", 4, || now).unwrap());
    }
}
