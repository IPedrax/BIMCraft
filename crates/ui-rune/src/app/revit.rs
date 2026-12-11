//! Revit files in the window, a slice of `App` (the reader, the thread and the report text are `revit.rs`; the box over the window while a
//! file is read is `ui/revit.rs`). A file is read on a thread of its own while a box says so and holds the window still; what comes back
//! replaces the project as a new unsaved one, never put in the recent files, and a refusal, a panic or a lost thread is said in the status
//! bar. An import that left something out opens its report by itself, and the top bar offers it again while that project is the one open.

use std::path::{Path, PathBuf};

use bimcraft_core::import::Imported;
use bimcraft_i18n::msg;

use super::App;
use crate::discipline::report::Format;
use crate::forms;
use crate::lang::{t, tf};
use crate::revit::{self, Importer, Job};

/// The most characters of a reader's refusal the status bar is given: what a panic or a damaged file says is hostile text.
const MAX_REFUSAL: usize = 2_000;

impl App {
    /// Gives the window the reader of Revit files (`revit::reader`): without one it offers no `.rvt` and says why when given one.
    pub fn use_revit(&mut self, reader: Option<Importer>) {
        self.revit.reader = reader;
    }

    /// A file to open once the window is up, as the command line names one (`project::opens_later`): the window comes first, because a Revit
    /// file takes minutes to read, and a family opens in a document of its own. `poll_revit` opens it, as any file is opened (`open_path`).
    pub fn open_later(&mut self, path: PathBuf) {
        self.revit.later = Some(path);
    }

    /// Whether a Revit file is being read: the box is up, and what the window does to the project waits.
    pub fn importing(&self) -> bool {
        self.revit.job.is_some()
    }

    /// The name of the file being read, while one is.
    pub fn importing_file(&self) -> Option<&str> {
        self.revit.job.as_ref().map(|j| j.file.as_str())
    }

    /// Starts reading a Revit file on a thread of its own, when this window has a reader and is not reading one already. Whether it
    /// started: the project is replaced later, by [`poll_revit`](Self::poll_revit), and only if the file comes through. Why not, when it
    /// did not, is in the status bar.
    pub fn open_revit(&mut self, path: &Path) -> bool {
        let file = revit::file_name(path);
        if !revit::is_project(path) {
            let template = msg!("Couldn't open {}: a Revit family or template is not read, only a project (.rvt)");
            self.message = Some(tf(template, &[&file]));
            return false;
        }
        let Some(reader) = self.revit.reader.clone() else {
            let template = msg!(
                "{}: this build of BIMCraft was made without Revit support (`--no-default-features`); build with the default `rvt` feature to read Revit files"
            );
            self.message = Some(tf(template, &[&file]));
            return false;
        };
        if self.revit.job.is_some() {
            return false;
        }
        match Job::start(reader, path) {
            Ok(job) => {
                self.message = None;
                self.revit.job = Some(job);
                // The box is over the project, which is what the file replaces: a family document shown is put aside (it stays open).
                self.show_project();
                true
            }
            Err(why) => {
                self.message = Some(tf("Couldn't open {}: {}", &[&file, &forms::cut(&why, MAX_REFUSAL)]));
                false
            }
        }
    }

    /// Every frame: the file named on the command line is opened once the window is up, and the answer of the import is taken when it has
    /// come (the project replaces this one, or the status bar says why not). True when something changed, so the view runs again.
    pub fn poll_revit(&mut self) -> bool {
        let mut changed = false;
        if let Some(file) = self.revit.later.take() {
            self.open_path(file);
            changed = true;
        }
        let Some(job) = &self.revit.job else { return changed };
        let Some(answer) = job.poll() else { return changed };
        let file = job.file.clone();
        self.revit.job = None;
        match answer {
            Ok(imported) => self.install_revit(&file, imported),
            Err(why) => self.message = Some(tf("Couldn't open {}: {}", &[&file, &forms::cut(&why, MAX_REFUSAL)])),
        }
        // A Don't Save that let this read start was for this replace alone (`app/guard.rs` leaves it set while the read runs).
        self.autosave.given_up = false;
        true
    }

    /// A Revit project that came in is the project now: new, unsaved (saving asks for a `.bimc` name) and in no list of recent files.
    fn install_revit(&mut self, file: &str, imported: Imported) {
        let elements = imported.model.elements.len();
        let left = imported.skipped.iter().filter_map(|n| revit::count_left_out(n)).sum::<usize>();
        let counts = revit::tally(&imported.model);
        let (schema, notes, uid) = (imported.schema, imported.skipped, imported.model.uid);
        let saved = std::sync::Arc::clone(&self.saved_model);
        self.session.reset(imported.model, None);
        self.forget_old_project();
        // The import is work nobody has saved (it is no file yet), so closing or replacing it asks, as for a recovery copy.
        self.saved_model = saved;
        self.dialogs.clear();
        self.settle();
        let count = if elements == 1 { t("1 element").to_string() } else { tf("{} elements", &[&elements.to_string()]) };
        self.message = Some(tf("Opened from {}: {}, {} left out.", &[&schema, &count, &left.to_string()]));
        self.revit.report = Some((uid, revit::report_text(file, &schema, &counts, &notes)));
        // The report comes up by itself when the import has something to say: nothing pops up over a clean one.
        if !notes.is_empty() {
            self.open_revit_report();
        }
    }

    /// Whether the last import's report is about the project that is open: the top bar offers it then.
    pub fn revit_report_ready(&self) -> bool {
        self.revit.report.as_ref().is_some_and(|(uid, _)| *uid == self.session.model.uid)
    }

    /// Shows the last import's report in its dialog (Copy takes all of it), while the project open is the one it is about.
    pub fn open_revit_report(&mut self) {
        let Some((uid, text)) = self.revit.report.as_ref() else { return };
        if *uid != self.session.model.uid {
            return;
        }
        let text = text.clone();
        self.open_report(t("Revit import report").to_string(), &text, Format::Text);
    }
}

#[cfg(test)]
mod tests;
