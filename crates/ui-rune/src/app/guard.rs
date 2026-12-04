//! The close guard: what would drop the project's unsaved changes asks first, as egui's `guard` does (Save, Don't Save, Cancel). Closing
//! the window, a Quit from the macOS Dock, a file the system hands over (Open With, the Dock, a drop on the window) and a recovery copy
//! opened over a modified project all come here; a clean project does what was asked at once. The family documents with changes are
//! asked about first, each in its own window (`families.closing`), and an update going in holds the window. The windows are
//! `ui/guard.rs`; Open and New from the Start dialog do not come here yet.

use std::path::PathBuf;

use bimcraft_core::autosave::Backup;
use bimcraft_core::files;
use bimcraft_update::State;

use super::App;
use crate::family::DocId;

/// A step that would drop unsaved changes, waiting on the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pending {
    /// Closing the window, or quitting from the Dock.
    Close,
    /// A file the system handed over, or a drop brought.
    OpenPath(PathBuf),
    /// A recovery copy, which opens as unsaved work.
    Recover(Backup),
}

/// What the user answered to "Save changes to {name}?".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Save,
    Discard,
    Cancel,
}

/// What the window has still to do for an answer: closing is the window's, and so is asking where to save.
#[derive(Debug, PartialEq, Eq)]
pub enum Next {
    Nothing,
    Close,
    /// Save As first (the project has no file); then the step goes on with the path it was saved to (`saved_as_then`).
    SaveAs(Pending),
}

#[derive(Default)]
pub struct Guard {
    /// The question on screen: what waits for its answer.
    pub asking: Option<Pending>,
    /// The family document whose own question a close waits on.
    documents: Option<DocId>,
}

impl App {
    /// Whether a question about unsaved changes or a recovery copy is on screen, in a window of its own over the project.
    pub fn guard_asking(&self) -> bool {
        self.guard.asking.is_some() || self.recovery_asking()
    }

    /// An update is being put in place: the window closes by itself when it is in.
    pub(super) fn guard_installing(&self) -> bool {
        self.updater.as_ref().is_some_and(|s| matches!(s.updater.state(), State::Installing { .. }))
    }

    /// `p` asked of the user when the project has changes, else done now. True when it was done and is a close, which only the window can do.
    pub(super) fn ask_or_do(&mut self, p: Pending) -> bool {
        if !self.dirty() {
            return self.proceed(p);
        }
        // The question is the project's: one dialog at a time, over the project's window.
        self.close_menu();
        self.dialogs.clear();
        self.families.show_project();
        self.guard.asking = Some(p);
        false
    }

    /// Does `p`: true for a close, which the caller does with the window.
    fn proceed(&mut self, p: Pending) -> bool {
        match p {
            Pending::Close => return true,
            Pending::OpenPath(path) => {
                // The changes were given up for this file: if it did not open they are still there, and still unsaved.
                if !self.open_path(path) {
                    self.autosave.given_up = false;
                }
            }
            Pending::Recover(backup) => {
                if !self.recover_backup(backup) {
                    self.autosave.given_up = false;
                }
            }
        }
        false
    }

    /// The window was asked to close (the close button, Alt+F4, the Dock's Quit): true when nothing is in the way. Else a question is put
    /// to the user and the window stays; the answer closes it (`Next::Close`).
    pub fn close_asked(&mut self) -> bool {
        // An update being put in place holds the window: it closes when it is in.
        if self.guard_installing() {
            return false;
        }
        // One question at a time: the answer to the one on screen comes first.
        if self.guard.asking.is_some() || self.families.closing.is_some() || self.families.asking.is_some() {
            return false;
        }
        // The family documents with changes are asked about first, each in its own window.
        let unsaved = self.families.names().into_iter().map(|(id, _)| id).find(|id| self.families.get(*id).is_some_and(|d| d.unsaved()));
        if let Some(id) = unsaved {
            self.families.activate(id);
            self.close_family(id);
            self.guard.documents = Some(id);
            return false;
        }
        self.ask_or_do(Pending::Close)
    }

    /// Every frame: a close that waited for a family document's question goes on once it is answered. `(changed, close)`: whether the
    /// window is to be closed now.
    pub fn guard_poll(&mut self) -> (bool, bool) {
        let Some(id) = self.guard.documents else { return (false, false) };
        if self.families.closing.is_some() || self.families.asking.is_some() {
            return (false, false);
        }
        self.guard.documents = None;
        // The document still open (Cancel, or a load that failed) calls the close off; the others are asked about in turn, then the project.
        let close = self.families.get(id).is_none() && self.close_asked();
        (true, close)
    }

    /// Files the system handed over (Open With, the Dock) or a drop brought: the last one opens, asking first about unsaved changes. A family
    /// replaces nothing, so it opens at once.
    pub fn open_requested(&mut self, paths: &[PathBuf]) {
        if self.guard_installing() || self.guard_asking() {
            return;
        }
        let Some(path) = paths.last() else { return };
        if files::is_family(path) {
            self.open_family_file(path);
        } else {
            self.ask_or_do(Pending::OpenPath(path.clone()));
        }
    }

    /// The answer to "Save changes to {name}?". What the window has still to do is in the result.
    pub fn answer_unsaved(&mut self, choice: Choice) -> Next {
        let Some(pending) = self.guard.asking.take() else { return Next::Nothing };
        match choice {
            Choice::Cancel => Next::Nothing,
            Choice::Discard => {
                self.autosave.given_up = true;
                self.finish(pending)
            }
            Choice::Save if !self.has_file() => Next::SaveAs(pending),
            Choice::Save => {
                // A Save that fails goes no further: the project stays as it was, and the status bar says why.
                if self.save() { self.finish(pending) } else { Next::Nothing }
            }
        }
    }

    /// The project has been asked where to go (Save As) for `pending`: it goes on when it was saved, and not when the dialog was
    /// cancelled (which never comes here) or the save failed.
    pub fn saved_as_then(&mut self, pending: Pending, path: PathBuf) -> Next {
        if self.save_as(path) { self.finish(pending) } else { Next::Nothing }
    }

    fn finish(&mut self, p: Pending) -> Next {
        if self.proceed(p) { Next::Close } else { Next::Nothing }
    }
}

#[cfg(test)]
mod tests;
