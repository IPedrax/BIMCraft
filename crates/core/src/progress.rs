//! How far a long command has got, and whether whoever waits for it has given up: what a front end shows while it opens a big
//! project on a thread of its own, and its Cancel. A session holds one ([`crate::engine::Session::progress`]); a command that
//! reads a file passes it to the read's [`crate::memory::Budget`], so every place a read checks its memory is a place it stops
//! when cancelled, with nothing changed.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// What a cancelled command says.
pub const CANCELLED: &str = "cancelled";

/// A long command's progress: the stage it is at, how much of it is done of how much, and whether to stop.
#[derive(Debug, Default)]
pub struct Progress {
    stage: Mutex<&'static str>,
    /// A script's own stage, which is text at runtime rather than a `&'static str`: `@progress … <stage>`.
    label: Mutex<String>,
    done: AtomicU64,
    total: AtomicU64,
    /// The batch number a script last reported with `@batch <n>`: 0 when none, so the window shows its own batch.
    batch: AtomicU64,
    cancel: AtomicBool,
    /// Why it was cancelled: a person's Cancel or the batch's hang guard.
    why: Mutex<String>,
}

impl Progress {
    pub fn new() -> Progress {
        Progress::default()
    }

    /// A new stage, `total` steps long (0: not counted).
    pub fn stage(&self, stage: &'static str, total: u64) {
        if let Ok(mut s) = self.stage.lock() {
            *s = stage;
        }
        self.done.store(0, Ordering::Relaxed);
        self.total.store(total, Ordering::Relaxed);
    }

    /// `n` more steps of the stage done.
    pub fn step(&self, n: u64) {
        self.done.fetch_add(n, Ordering::Relaxed);
    }

    /// The stage, and how far through it: a fraction from 0 to 1, none where it isn't counted.
    pub fn now(&self) -> (&'static str, Option<f32>) {
        let stage = self.stage.lock().map_or("", |s| *s);
        let (done, total) = (self.done.load(Ordering::Relaxed), self.total.load(Ordering::Relaxed));
        (stage, (total > 0).then(|| (done.min(total) as f64 / total as f64) as f32))
    }

    /// What a script reports: absolute `done` of `total`, and its own stage. The end of a batch does not reset it.
    pub fn reported(&self, done: u64, total: u64, stage: &str) {
        self.done.store(done, Ordering::Relaxed);
        self.total.store(total, Ordering::Relaxed);
        if let Ok(mut label) = self.label.lock() {
            *label = stage.to_string();
        }
    }

    /// `done` and `total` as a script last reported them (0, 0 when it has not).
    pub fn counts(&self) -> (u64, u64) {
        (self.done.load(Ordering::Relaxed), self.total.load(Ordering::Relaxed))
    }

    /// The batch number a script reported with `@batch <n>`: only the label under the progress bar, not a call or undo step.
    pub fn reported_batch(&self, n: u64) {
        self.batch.store(n, Ordering::Relaxed);
    }

    /// The last batch a script reported, or 0 when none has been reported in this run.
    pub fn batch(&self) -> u64 {
        self.batch.load(Ordering::Relaxed)
    }

    /// Forgets the script's reported batch before the next host batch: the window falls back to its own batch number.
    pub fn clear_reported_batch(&self) {
        self.batch.store(0, Ordering::Relaxed);
    }

    /// The stage a script last reported.
    pub fn label(&self) -> String {
        self.label.lock().map(|label| label.clone()).unwrap_or_default()
    }

    /// Asks the command to stop at the next place it looks.
    pub fn cancel(&self) {
        self.cancel_with(CANCELLED);
    }

    /// Asks it to stop with a reason the guest and the window read: a person's Cancel or the batch's hang guard.
    pub fn cancel_with(&self, why: &str) {
        if let Ok(mut reason) = self.why.lock() {
            *reason = why.to_string();
        }
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// Why it was cancelled, or `cancelled`.
    pub fn why(&self) -> String {
        self.why.lock().map(|why| why.clone()).unwrap_or_else(|_| CANCELLED.to_string())
    }

    /// An error once cancelled.
    pub fn check(&self) -> Result<(), String> {
        if self.cancelled() { Err(self.why()) } else { Ok(()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_says_its_stage_and_fraction_and_stops_once_cancelled() {
        let p = Progress::new();
        assert_eq!(p.now(), ("", None));
        p.stage("Reading elements", 4);
        p.step(1);
        assert_eq!(p.now(), ("Reading elements", Some(0.25)));
        p.step(10);
        assert_eq!(p.now().1, Some(1.0), "never past the whole");
        assert!(p.check().is_ok());
        p.cancel();
        assert_eq!(p.check(), Err(CANCELLED.to_string()));
    }

    #[test]
    fn a_script_batch_is_kept_until_cleared() {
        let p = Progress::new();
        assert_eq!(p.batch(), 0);
        p.reported_batch(3);
        assert_eq!(p.batch(), 3);
        p.reported_batch(0);
        assert_eq!(p.batch(), 0);
        p.reported_batch(2);
        p.clear_reported_batch();
        assert_eq!(p.batch(), 0);
    }
}
