//! Recovery copies, the window's side: the policy over the core's background writer (`bimcraft_core::autosave`), as egui's `autosave.rs`
//! has it. While the project has unsaved changes a snapshot of it is written every few minutes, beside its file (to the system's temp
//! folder while it has none); a save, or a close that gives the changes up, takes the snapshot away; and a start that finds one offers to
//! bring it back (`recovery_recover`). The disk work is all the worker thread's: only an `Arc` of the committed model crosses to it.
//! A window made by a test has no worker until the test turns it on (`enable_autosave`), so no test touches a real recovery folder.
//!
//! The one difference from egui: a project replaced with changes nobody answered for (a path that does not ask first) keeps its copy, and
//! the next start offers it, where egui's windows always ask first and so can delete it.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use bimcraft_core::autosave::{Backup, Notice, Worker, backup_path};
use bimcraft_core::ids::Guid;
use bimcraft_core::model::Model;
use serde_json::json;

use super::App;
use crate::lang::tf;
use crate::project::{Source, Start};
use crate::settings;

/// The minutes between snapshots when `settings.json` says nothing (egui's default), and the most it may say.
const DEFAULT_MINUTES: u32 = 2;
const MAX_MINUTES: u64 = 120;
/// How long a closing window waits for the worker to take a copy away: a process that exits does not wait for its threads.
const EXIT_WAIT: Duration = Duration::from_millis(300);
/// How soon the window comes back for what the worker is still doing, seconds.
const WORKING: f64 = 0.05;

pub struct Autosave {
    worker: Option<Worker>,
    root: PathBuf,
    temporary: PathBuf,
    project: Option<PathBuf>,
    /// Where the next snapshot goes.
    pub active: Option<PathBuf>,
    /// The minutes between snapshots; none is off.
    pub interval_minutes: u32,
    /// The window's clock, seconds, when the next snapshot is due.
    pub next_due: f64,
    snapshot: Weak<Model>,
    generation: u64,
    discovering: usize,
    busy: bool,
    /// The recovery copies found and not yet answered for, the first being the one the dialog shows.
    pub candidates: Vec<Backup>,
    pub show_recovery: bool,
    deleting: Option<PathBuf>,
    pub recovery_error: Option<String>,
    retired: Vec<PathBuf>,
    /// Removals asked of the worker and not yet answered.
    removing: usize,
    /// The project had unsaved changes when the window was last polled.
    unsaved: bool,
    /// The user gave the changes up (Don't Save), so no copy is kept for them.
    pub(super) given_up: bool,
    /// A recovery is under way: replacing the project must not start a document of its own.
    recovering: bool,
}

impl Default for Autosave {
    fn default() -> Self {
        Self {
            worker: None,
            root: PathBuf::new(),
            temporary: PathBuf::new(),
            project: None,
            active: None,
            interval_minutes: DEFAULT_MINUTES,
            next_due: f64::from(DEFAULT_MINUTES) * 60.0,
            snapshot: Weak::new(),
            generation: 0,
            discovering: 0,
            busy: false,
            candidates: Vec::new(),
            show_recovery: false,
            deleting: None,
            recovery_error: None,
            retired: Vec::new(),
            removing: 0,
            unsaved: false,
            given_up: false,
            recovering: false,
        }
    }
}

impl Autosave {
    fn protected(&self, path: &Path) -> bool {
        self.candidates.iter().any(|b| b.path == path)
    }

    fn reset_timer(&mut self, now: f64) {
        self.next_due = now + f64::from(self.interval_minutes.max(1)) * 60.0;
    }

    fn discover(&mut self, project: Option<PathBuf>) -> Result<(), String> {
        if let Some(worker) = &self.worker {
            worker.discover(project, self.generation)?;
            self.discovering += 1;
        }
        Ok(())
    }

    fn select_destination(&mut self, project: Option<&Path>) {
        let named = project.map(backup_path);
        let next = named.filter(|p| !self.protected(p)).unwrap_or_else(|| self.temporary.clone());
        if let Some(old) = self.active.replace(next.clone())
            && old != next
            && !self.protected(&old)
            && !self.retired.contains(&old)
        {
            // Keep a temporary fallback until a replacement snapshot or manual Save succeeds.
            self.retired.push(old);
        }
    }
}

impl App {
    /// Turns recovery copies on, once the window has its settings: the worker thread, the interval `settings.json` asks, the copies left in
    /// `temporary_directory` by windows that died, and, when `start` named a project that would not open, the copy beside it.
    pub fn enable_autosave(&mut self, temporary_directory: PathBuf, start: &Start) {
        match Worker::start(temporary_directory.clone(), || {}) {
            Ok(worker) => {
                self.autosave.worker = Some(worker);
                self.autosave.root = temporary_directory;
                self.autosave.interval_minutes = self.autosave_minutes();
                self.autosave_document();
                if let Err(e) = self.autosave.discover(None) {
                    self.autosave_error(&e);
                }
                // Even a damaged original can have a healthy recovery copy.
                if let Source::File(path) = &start.source
                    && self.message.is_some()
                    && !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("ifc"))
                {
                    self.inspect_recovery(path.clone());
                }
            }
            Err(e) => self.autosave_error(&e),
        }
    }

    /// The minutes between snapshots `settings.json` asks for (0 is off, as egui's Settings > Files has it); two when it says nothing.
    fn autosave_minutes(&self) -> u32 {
        let kept = self.prefs.path.as_deref().and_then(settings::read);
        kept.and_then(|v| v["autosave_minutes"].as_u64())
            .filter(|n| *n <= MAX_MINUTES)
            .and_then(|n| u32::try_from(n).ok())
            .unwrap_or(DEFAULT_MINUTES)
    }

    /// Looks for the recovery copy of `project`, which is offered when there is one.
    pub fn inspect_recovery(&mut self, project: PathBuf) {
        if let Err(e) = self.autosave.discover(Some(project)) {
            self.autosave_error(&e);
        }
    }

    /// A new document is the window's (a project opened, made or recovered): its snapshots go to a place of their own, and the copies found
    /// for the old project are let go.
    pub(super) fn autosave_document(&mut self) {
        if self.autosave.worker.is_none() {
            return;
        }
        self.autosave.generation += 1;
        self.autosave.discovering = 0;
        self.autosave.snapshot = Weak::new();
        self.autosave.project = self.session.path.clone();
        self.autosave.recovery_error = None;
        self.autosave.given_up = false;
        self.autosave.unsaved = false;
        // Saved projects are rediscovered when opened again. Postponed copies stay on disk.
        if let Some(worker) = &self.autosave.worker {
            for backup in &self.autosave.candidates {
                if backup.project.is_some() {
                    let _ = worker.release(backup.path.clone());
                }
            }
        }
        self.autosave.candidates.retain(|b| b.project.is_none());
        self.autosave.show_recovery = !self.autosave.candidates.is_empty();
        self.autosave.temporary = backup_path(&self.autosave.root.join(format!("untitled-{}", Guid::new())));
        self.autosave.select_destination(self.session.path.as_deref());
        self.autosave.reset_timer(self.now);
        if let Some(project) = self.session.path.clone() {
            self.inspect_recovery(project);
        }
    }

    /// The project was replaced (`forget_old_project`): its copy goes when nothing unsaved is lost with it, and a document of its own begins.
    pub(super) fn autosave_replaced(&mut self) {
        if self.autosave.recovering {
            return;
        }
        if self.autosave.given_up || !self.autosave.unsaved {
            self.retire_autosave();
        } else {
            // Changes nobody answered for: the copy stays on disk, and the next start offers it.
            self.autosave.active = None;
        }
        self.autosave_document();
    }

    fn autosave_error(&mut self, e: &str) {
        self.message = Some(tf("Recovery copy: {}", &[e]));
    }

    fn remove_autosave(&mut self, path: PathBuf) {
        match self.autosave.worker.as_ref().map(|w| w.remove(path)) {
            Some(Ok(())) => self.autosave.removing += 1,
            Some(Err(e)) => self.autosave_error(&e),
            None => {}
        }
    }

    /// Ordered after any pending snapshot; unresolved recovery copies are always preserved.
    pub(super) fn retire_autosave(&mut self) {
        self.cleanup_retired_autosaves();
        if let Some(path) = self.autosave.active.take()
            && !self.autosave.protected(&path)
            && self.autosave.discovering == 0
        {
            self.remove_autosave(path);
        }
    }

    fn cleanup_retired_autosaves(&mut self) {
        for path in std::mem::take(&mut self.autosave.retired) {
            if !self.autosave.protected(&path) {
                self.remove_autosave(path);
            }
        }
    }

    /// The project was saved (Save, Save As): its recovery copy is no longer needed, and the next goes where the file is.
    pub(super) fn autosave_saved(&mut self) {
        if self.autosave.worker.is_none() {
            return;
        }
        self.autosave.given_up = false;
        self.retire_autosave();
        if self.autosave.project != self.session.path {
            self.autosave.project = self.session.path.clone();
            // Save As can target a project with a recovery copy of its own. Discover it before starting new snapshots; never delete a
            // backup this window has not inspected.
            if let Some(project) = self.session.path.clone() {
                self.inspect_recovery(project);
            }
        }
        self.autosave.select_destination(self.session.path.as_deref());
        self.autosave.snapshot = Weak::new();
        self.autosave.reset_timer(self.now);
    }

    /// Takes in what the worker has finished. True when any note came, which may have changed what the dialog shows.
    fn take_autosave_notices(&mut self) -> bool {
        let mut any = false;
        while let Some(note) = self.autosave.worker.as_mut().and_then(Worker::poll) {
            any = true;
            match note {
                Notice::Saved { path, snapshot, result } => {
                    self.autosave.busy = false;
                    if self.autosave.active.as_ref() == Some(&path) && self.autosave.snapshot.ptr_eq(&snapshot) {
                        match result {
                            Ok(()) => self.cleanup_retired_autosaves(),
                            Err(e) => {
                                self.autosave.snapshot = Weak::new();
                                self.autosave_error(&e);
                            }
                        }
                    }
                }
                Notice::Removed { path, result } => {
                    self.autosave.removing = self.autosave.removing.saturating_sub(1);
                    if self.autosave.deleting.as_ref() == Some(&path) {
                        self.autosave.deleting = None;
                        if result.is_ok() {
                            self.autosave.recovery_error = None;
                            self.autosave.candidates.retain(|b| b.path != path);
                            self.autosave.show_recovery = !self.autosave.candidates.is_empty();
                            self.autosave.select_destination(self.session.path.as_deref());
                            self.autosave.snapshot = Weak::new();
                        } else if let Err(e) = &result {
                            self.autosave.recovery_error = Some(e.clone());
                        }
                    }
                    if let Err(e) = result {
                        self.autosave_error(&e);
                    }
                }
                Notice::Discovered { generation, result } if generation == self.autosave.generation => {
                    self.autosave.discovering = self.autosave.discovering.saturating_sub(1);
                    match result {
                        Ok(backups) => {
                            for backup in backups {
                                if !self.autosave.candidates.contains(&backup) {
                                    self.autosave.candidates.push(backup);
                                    self.autosave.show_recovery = true;
                                }
                            }
                            self.autosave.select_destination(self.session.path.as_deref());
                        }
                        Err(e) => self.autosave_error(&e),
                    }
                }
                Notice::Discovered { result: Ok(backups), .. } => {
                    if let Some(worker) = &self.autosave.worker {
                        for backup in backups {
                            if self.autosave.active.as_ref() != Some(&backup.path) && !self.autosave.protected(&backup.path) {
                                let _ = worker.release(backup.path);
                            }
                        }
                    }
                }
                Notice::Discovered { .. } => {}
            }
        }
        any
    }

    /// Every frame: what the worker finished is taken in, and a snapshot is queued when one is due and the project has changed since the
    /// last. True when the notes changed what is shown; and the seconds until the window must come back (the timer, or the worker's work).
    pub fn poll_autosave(&mut self) -> (bool, Option<f64>) {
        self.autosave.unsaved = self.dirty();
        let changed = self.take_autosave_notices();
        // A Co-Work guest's project is the host's, whose autosave keeps it.
        let timed = self.autosave.worker.is_some() && self.autosave.interval_minutes > 0 && !self.cowork_guest();
        if timed && self.now >= self.autosave.next_due {
            self.snapshot_if_changed();
            self.autosave.reset_timer(self.now);
        }
        let working = self.autosave.discovering > 0 || self.autosave.busy || self.autosave.removing > 0;
        let timer = timed.then(|| (self.autosave.next_due - self.now).clamp(0.0, 1e6));
        let wake = match (working.then_some(WORKING), timer) {
            (Some(w), Some(t)) => Some(w.min(t)),
            (w, t) => w.or(t),
        };
        (changed, wake)
    }

    /// Captures only committed model state (an unfinished sketch is kept by its tool), and never queues a second snapshot behind one.
    fn snapshot_if_changed(&mut self) {
        if !self.dirty() || self.autosave.discovering != 0 || self.autosave.busy {
            return;
        }
        // A copy retired while the project stayed open (an update that failed to go in) has its place chosen again.
        if self.autosave.active.is_none() {
            self.autosave.select_destination(self.session.path.as_deref());
        }
        let same = self.autosave.snapshot.upgrade().is_some_and(|m| Arc::ptr_eq(&m, &self.session.model));
        let Some(path) = self.autosave.active.clone().filter(|_| !same) else { return };
        let snapshot = Arc::clone(&self.session.model);
        let queued = self.autosave.worker.as_mut().map(|w| w.save(path, Arc::clone(&snapshot)));
        match queued {
            Some(Ok(true)) => {
                self.autosave.snapshot = Arc::downgrade(&snapshot);
                self.autosave.busy = true;
            }
            Some(Err(e)) => self.autosave_error(&e),
            _ => {}
        }
    }

    /// The window is closing (`App::on_close`): the copy goes when nothing unsaved is lost with it, a project that is as saved or changes
    /// the user gave up. The worker is given a moment to do it, because a process that exits does not wait for its threads.
    pub fn autosave_exit(&mut self) {
        if self.dirty() && !self.autosave.given_up {
            return;
        }
        self.retire_autosave();
        let until = Instant::now() + EXIT_WAIT;
        while self.autosave.removing > 0 && Instant::now() < until {
            self.take_autosave_notices();
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Whether a recovery copy waits for an answer in a window of its own: not while another question is on screen or an update is going in.
    pub fn recovery_asking(&self) -> bool {
        self.autosave.show_recovery && !self.autosave.candidates.is_empty() && self.guard.asking.is_none() && !self.guard_installing()
    }

    /// Recover: the first copy opens as unsaved work, asking first about the changes of the project it replaces.
    pub fn recovery_recover(&mut self) {
        let Some(backup) = self.autosave.candidates.first().cloned() else { return };
        self.autosave.show_recovery = false;
        self.ask_or_do(super::guard::Pending::Recover(backup));
    }

    /// Discard: the first copy is deleted (the worker says when it has been).
    pub fn recovery_discard(&mut self) {
        let Some(path) = self.autosave.candidates.first().map(|b| b.path.clone()) else { return };
        if self.autosave.deleting.is_none() {
            self.autosave.deleting = Some(path.clone());
            self.remove_autosave(path);
        }
    }

    /// Postpone: the copy stays where it is, and the dialog goes until the next project is opened.
    pub fn recovery_postpone(&mut self) {
        self.autosave.show_recovery = false;
    }

    /// Opens a recovery copy as the project, unsaved: `recover` through the core, then as Open does. False when it would not open, which the
    /// dialog says.
    pub(super) fn recover_backup(&mut self, backup: Backup) -> bool {
        let mut params = json!({"path": backup.path.to_string_lossy()});
        if let (Some(project), Some(map)) = (&backup.project, params.as_object_mut()) {
            map.insert("project".into(), json!(project.to_string_lossy()));
        }
        let saved = Arc::clone(&self.saved_model);
        if let Err(why) = self.exec("recover", &params) {
            self.autosave.recovery_error = Some(why.clone());
            self.autosave.show_recovery = true;
            self.message = Some(why);
            return false;
        }
        self.message = None;
        self.retire_autosave();
        self.autosave.recovering = true;
        self.forget_old_project();
        self.autosave.recovering = false;
        self.settle();
        // It stays modified: a recovery copy is work nobody has saved.
        self.saved_model = saved;
        self.autosave.candidates.retain(|b| b != &backup);
        self.autosave.recovery_error = None;
        self.autosave.show_recovery = !self.autosave.candidates.is_empty();
        self.autosave.generation += 1;
        self.autosave.discovering = 0;
        self.autosave.active = Some(backup.path.clone());
        self.autosave.project = backup.project.clone();
        if backup.project.is_none() {
            self.autosave.temporary = backup.path;
        }
        self.autosave.snapshot = Arc::downgrade(&self.session.model);
        self.autosave.reset_timer(self.now);
        true
    }
}

#[cfg(test)]
mod tests;
