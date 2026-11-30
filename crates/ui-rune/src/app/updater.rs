//! The updater's slice of `App`: what the banner says (a newer BIMCraft is out, coming down, ready, being put in place), what a press on it
//! asks, and the two things Settings holds (the check at startup, and a check now). Checking, downloading and installing are
//! `bimcraft-update`'s; this reads its state and passes the user's clicks on. A window starts with no updater, so a test never phones
//! home: `lib.rs`'s `start` attaches one, and a test gives its own, on the crate's fake network.

use std::path::PathBuf;
use std::sync::atomic::Ordering;

use bimcraft_update::prefs::Prefs;
use bimcraft_update::{Note, State, Updater};

use super::App;
use crate::lang::tf;

/// The updater, and where its preferences are kept (to say which version was skipped).
pub struct Slot {
    pub updater: Updater,
    pub prefs: Option<PathBuf>,
}

/// What the banner shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Banner {
    Available { version: String, current: String, installable: bool },
    Downloading { version: String, percent: u32 },
    Ready { version: String },
    Installing { version: String },
}

/// What a press on the banner asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Update,
    Later,
    Skip,
    Restart,
}

impl App {
    /// Gives the window its updater (the desktop's `start` does): `prefs` is where it keeps what the user chose.
    pub fn attach_updater(&mut self, updater: Updater, prefs: Option<PathBuf>) {
        self.updater = Some(Slot { updater, prefs });
    }

    /// Once a frame: takes what the updater's threads have finished and says in the status bar what a check, a download or an install came
    /// to. Whether anything changed, and whether an install went through: the window has to close then, for the new version to take its place.
    pub fn poll_updater(&mut self) -> (bool, bool) {
        let before = self.updater_banner();
        let Some(slot) = self.updater.as_mut() else { return (false, false) };
        let note = slot.updater.poll();
        let current = slot.updater.current().to_string();
        // An offer, a download's progress and a restart that is ready come with no note: the banner is what changed.
        let changed = self.updater_banner() != before;
        let said = match note {
            None => return (changed, false),
            Some(Note::UpToDate) => tf("BIMCraft {} is up to date.", &[&current]),
            Some(Note::CheckFailed(e)) => tf("Couldn't check for updates: {}", &[&e]),
            Some(Note::DownloadFailed(e)) => tf("Couldn't download the update: {}", &[&e]),
            Some(Note::InstallFailed(e)) => tf("Couldn't install the update: {}", &[&e]),
            Some(Note::Installed) => return (true, true),
        };
        self.message = Some(said);
        (true, false)
    }

    /// Whether the updater has work under way that will need a frame to be heard: a check or a download.
    pub fn updater_busy(&self) -> bool {
        self.updater
            .as_ref()
            .is_some_and(|s| s.updater.checking() || matches!(s.updater.state(), State::Downloading { .. } | State::Installing { .. }))
    }

    /// What the banner has to say, if anything. A check that finds nothing says nothing here.
    pub fn updater_banner(&self) -> Option<Banner> {
        let u = &self.updater.as_ref()?.updater;
        let current = u.current().to_string();
        match u.state() {
            State::Idle => None,
            State::Available(r) => Some(Banner::Available { version: r.version.to_string(), current, installable: r.installer.is_some() }),
            State::Downloading { release, done } => {
                let size = release.installer.as_ref().map_or(1, |i| i.size).max(1);
                let fraction = (done.load(Ordering::Relaxed) as f64 / size as f64).clamp(0.0, 1.0);
                Some(Banner::Downloading { version: release.version.to_string(), percent: (fraction * 100.0) as u32 })
            }
            State::Ready { release, .. } => Some(Banner::Ready { version: release.version.to_string() }),
            State::Installing { release, .. } => Some(Banner::Installing { version: release.version.to_string() }),
        }
    }

    /// The release page of the version on offer, where Download and What's new go.
    pub fn updater_page(&self) -> Option<String> {
        match self.updater.as_ref()?.updater.state() {
            State::Available(r) | State::Downloading { release: r, .. } | State::Ready { release: r, .. } => Some(r.page.clone()),
            State::Idle | State::Installing { .. } => None,
        }
    }

    /// A press on the banner. Restart puts the update in place with this project to open again; the project's unsaved changes are not
    /// kept (Rune has no unsaved-changes guard yet, so the banner says to save first).
    pub fn updater_press(&mut self, press: Press) {
        let project = self.session.path.clone();
        let Some(slot) = self.updater.as_mut() else { return };
        match press {
            Press::Update => slot.updater.update_now(),
            Press::Later => slot.updater.later(),
            Press::Skip => {
                if let Err(e) = slot.updater.skip() {
                    self.message = Some(tf("Couldn't save the setting: {}", &[&e]));
                }
            }
            Press::Restart => slot.updater.install(project.as_deref()),
        }
    }

    /// Whether the check at startup is on; none when the window has no updater.
    pub fn updater_checks(&self) -> Option<bool> {
        self.updater.as_ref().map(|s| s.updater.checks_at_startup())
    }

    /// Settings: the check at startup on or off, kept at once. A refusal to save is said.
    pub fn set_updater_checks(&mut self, on: bool) {
        let Some(slot) = self.updater.as_mut() else { return };
        if let Err(e) = slot.updater.set_checks_at_startup(on) {
            self.message = Some(tf("Couldn't save the setting: {}", &[&e]));
        }
    }

    /// Settings: look for a newer version now, whatever the switch says.
    pub fn updater_check_now(&mut self) {
        if let Some(slot) = self.updater.as_mut() {
            slot.updater.check_now();
        }
    }

    /// The version the user asked not to hear about, as the preferences file keeps it.
    pub fn updater_skipped(&self) -> Option<String> {
        let path = self.updater.as_ref()?.prefs.as_deref()?;
        Prefs::load(path).skip.map(|v| v.to_string())
    }
}

#[cfg(test)]
mod tests;
