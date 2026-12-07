//! The Start dialog's state and what its handlers do, a slice of `App` (the dialog is `ui/start.rs`, the lists `recent.rs`): New, Open,
//! the sample house, the recent files and the templates New starts from. What it opens goes through the core's `open` and `new`
//! (`App::execute`), so a refusal is said in the dialog, and a project opened or saved is put first in the recent files, the file egui
//! keeps beside `settings.json`.

use std::path::{Path, PathBuf};

use serde_json::json;

use super::App;
use super::guard::Pending;
use crate::project::{self, Source};
use crate::recent;

/// The most characters of a refusal the dialog shows.
const MAX_REFUSAL: usize = 2_000;

/// The Start dialog, open: the lists as they were when it opened, and what stopped the last thing it did.
#[derive(Default)]
pub struct StartDialog {
    pub recent: Vec<PathBuf>,
    pub templates: Vec<PathBuf>,
    pub error: Option<String>,
    /// The categories of a New Family are listed (the New Family button, or Find, opened them).
    pub categories: bool,
}

impl App {
    /// Opens the Start dialog with the recent files and the templates the settings' folder keeps.
    pub fn open_start(&mut self) {
        let (recent, templates) = match &self.prefs.path {
            Some(settings) => (
                recent::read(&recent::recent_file(settings), recent::MAX_RECENT),
                recent::read(&recent::templates_file(settings), recent::MAX_TEMPLATES),
            ),
            None => (Vec::new(), Vec::new()),
        };
        self.close_menu();
        self.dialogs.clear();
        self.dialogs.start = Some(StartDialog { recent, templates, error: None, categories: false });
    }

    /// The Start dialog with the categories of a New Family listed (Find's New Family).
    pub fn open_start_families(&mut self) {
        self.open_start();
        self.start_categories(true);
    }

    /// The categories of a New Family listed, or put away again.
    pub fn start_categories(&mut self, on: bool) {
        if let Some(d) = self.dialogs.start.as_mut() {
            d.categories = on;
        }
    }

    /// New Family of `category`: its document opens over the project, and the dialog closes. A refusal is said in the dialog.
    pub fn start_new_family(&mut self, category: bimcraft_core::family::Category) -> bool {
        self.new_family(category) || self.start_family_refused()
    }

    /// Open Family from the file at `path`: as New Family does.
    pub fn start_open_family(&mut self, path: &Path) -> bool {
        self.open_family_file(path) || self.start_family_refused()
    }

    /// What the last family opening refused, moved from the status bar into the dialog.
    fn start_family_refused(&mut self) -> bool {
        let why = self.message.take().unwrap_or_default();
        self.start_refused(why)
    }

    /// New: an empty project, with nothing to undo. A project with changes asks first (`guard.rs`), and this is false until it is answered.
    pub fn start_new(&mut self) -> bool {
        if self.asked_first(Pending::Replace("new".into(), json!({}))) {
            return false;
        }
        match self.execute("new", &json!({})) {
            Ok(_) => {
                self.dialogs.clear();
                true
            }
            Err(why) => self.start_refused(why),
        }
    }

    /// The sample house, as the program starts on it. A project with changes asks first.
    pub fn start_sample(&mut self) -> bool {
        if self.asked_first(Pending::Sample) {
            return false;
        }
        self.open_sample()
    }

    /// The sample house opened, with no question: what an answered one goes on to.
    pub(super) fn open_sample(&mut self) -> bool {
        let (session, why) = project::load(&Source::Sample);
        if let Some(why) = why {
            return self.start_refused(why);
        }
        self.session = session;
        self.forget_old_project();
        self.settle();
        self.message = None;
        self.dialogs.clear();
        true
    }

    /// Opens a recent file or a template (a `.bimt` comes in as a new, unsaved project; the core's `open` clears its file). A family opens in
    /// its own document; any other file replaces the project, so a project with changes asks first. A Revit file is read on a thread of its own
    /// (`App::open_revit`), with the dialog closed for the box over the window.
    pub fn start_open(&mut self, path: &Path) -> bool {
        if bimcraft_core::files::is_family(path) {
            return self.start_open_family(path);
        }
        if self.asked_first(Pending::OpenPath(path.to_path_buf())) {
            return false;
        }
        if crate::revit::is_revit(path) {
            if self.open_revit(path) {
                self.dialogs.clear();
                return true;
            }
            let why = self.message.take().unwrap_or_default();
            return self.start_refused(why);
        }
        // The window has asked about unsaved changes before it gets here; without the flag `open` would save or refuse (#719).
        match self.execute("open", &json!({"path": path.to_string_lossy(), "discard_current": true})) {
            Ok(_) => {
                if self.session.path.is_some() {
                    self.note_recent(path);
                }
                self.dialogs.clear();
                true
            }
            Err(why) => self.start_refused(why),
        }
    }

    /// `path` put first in the recent files, in the file beside the settings; a file that cannot be written is said in the status bar.
    pub(super) fn note_recent(&mut self, path: &Path) {
        let Some(settings) = self.prefs.path.as_ref() else { return };
        let file = recent::recent_file(settings);
        let list = recent::pushed(&recent::read(&file, recent::MAX_RECENT), path);
        if let Err(why) = recent::write(&file, &list) {
            self.message = Some(why);
        }
    }

    /// `path`, a project or template file, added to the templates New offers.
    pub fn start_add_template(&mut self, path: &Path) -> bool {
        if !path.is_file() {
            return self.start_refused(crate::lang::tf("{} is not a file", &[&path.to_string_lossy()]));
        }
        self.start_templates(|list| recent::added(list, path))
    }

    /// Template `i` of the list taken out of it (the file stays where it is).
    pub fn start_remove_template(&mut self, i: usize) -> bool {
        self.start_templates(|list| recent::without(list, i))
    }

    /// The templates' file changed by `change`, whole or not at all, and the dialog's list read from it again.
    fn start_templates(&mut self, change: impl FnOnce(&[PathBuf]) -> Vec<PathBuf>) -> bool {
        let Some(settings) = self.prefs.path.clone() else {
            return self.start_refused(crate::lang::t("There is no settings folder to keep the list in").to_string());
        };
        let file = recent::templates_file(&settings);
        let list = change(&recent::read(&file, usize::MAX));
        if let Err(why) = recent::write(&file, &list) {
            return self.start_refused(why);
        }
        if let Some(d) = self.dialogs.start.as_mut() {
            d.templates = list.into_iter().take(recent::MAX_TEMPLATES).collect();
            d.error = None;
        }
        true
    }

    /// The core's refusal, said in the dialog, or in the status bar when the dialog is gone (a question about changes closed it).
    fn start_refused(&mut self, why: String) -> bool {
        match self.dialogs.start.as_mut() {
            Some(d) => d.error = Some(crate::forms::cut(&why, MAX_REFUSAL)),
            None => self.message = Some(why),
        }
        false
    }
}

#[cfg(test)]
mod tests;
