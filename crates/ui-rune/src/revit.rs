//! Revit files in the window, the part that needs no window: the reader the window is given (`bimcraft-rvt`'s, which is Apache-2.0 only
//! (docs/rvt-provenance.md) and so sits behind the `rvt` feature, as in `apps/bimcraft`), which files are Revit's, a file read on a thread of
//! its own behind `catch_unwind`, and what an import says about itself as text. What the window does with them (the project the file becomes,
//! the box held over it while a file is read) is `app/revit.rs` and `ui/revit.rs`. A window with no reader (a test that gives none, a build
//! with `--no-default-features`) offers no `.rvt` and says why when it is given one.

use std::any::Any;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use bimcraft_core::import::Imported;
use bimcraft_core::model::Model;

use crate::lang::{t, tf};
use crate::props::names::category;

/// Reads a Revit project into a model, or says why not. It runs on a thread of its own, and may take minutes on a big file.
pub type Importer = Arc<dyn Fn(&Path) -> Result<Imported, String> + Send + Sync>;

/// The reader a window is given: `bimcraft-rvt`'s, with the file's name for the model's when the file does not name it. None in a build
/// without the `rvt` feature.
#[cfg(feature = "rvt")]
pub fn reader() -> Option<Importer> {
    Some(Arc::new(|path: &Path| {
        let stem = path.file_stem().map_or_else(|| bimcraft_i18n::ui_msg!("Project").into(), |s| s.to_string_lossy().into_owned());
        bimcraft_rvt::import_path(path, &stem)
    }))
}

#[cfg(not(feature = "rvt"))]
pub fn reader() -> Option<Importer> {
    None
}

/// Whether `path` names a file of Revit's: a project (`.rvt`), a family (`.rfa`) or a template of either (`.rte`, `.rft`).
pub fn is_revit(path: &Path) -> bool {
    path.extension().is_some_and(|e| ["rvt", "rfa", "rte", "rft"].iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// Whether `path` names a Revit project, the one kind of Revit file the window reads: families and templates are not read here.
pub fn is_project(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("rvt"))
}

/// The last part of `path`, for the words that name a file.
pub fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned())
}

/// How many elements a note of an import says were left out: `N walls left out, why (ids …)` is N. Notes that say something
/// else (an element that came in, narrowed or moved) count none.
pub fn count_left_out(note: &str) -> Option<usize> {
    let (head, _) = note.split_once(", ")?;
    let (n, what) = head.split_once(' ')?;
    what.ends_with(" left out").then(|| n.parse().ok())?
}

/// What came in, by the model's category and how many, the most first.
pub fn tally(model: &Model) -> Vec<(String, usize)> {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for e in model.elements.values() {
        *counts.entry(e.category()).or_default() += 1;
    }
    let mut counts: Vec<(String, usize)> = counts.into_iter().map(|(c, n)| (c.to_string(), n)).collect();
    counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    counts
}

/// What an import said about itself, in plain text: what came in, what was left out and why, and what came in with a caveat. The dialog
/// shows it and Copy takes all of it, for pasting into an issue.
pub fn report_text(file: &str, schema: &str, counts: &[(String, usize)], notes: &[String]) -> String {
    let (left, noted): (Vec<&str>, Vec<&str>) = notes.iter().map(String::as_str).partition(|n| count_left_out(n).is_some());
    let left_out: usize = left.iter().filter_map(|n| count_left_out(n)).sum();
    let came_in: usize = counts.iter().map(|(_, n)| n).sum();
    let mut lines = vec![format!("{file} \u{b7} {schema}"), String::new(), tf("Came in: {}", &[&came_in.to_string()])];
    lines.extend(counts.iter().map(|(cat, n)| format!("{n} {}", category(cat, *n != 1))));
    lines.extend([String::new(), tf("Left out: {}", &[&left_out.to_string()])]);
    if left.is_empty() {
        lines.push(t("Nothing was left out.").to_string());
    }
    lines.extend(left.iter().map(|note| format!("\u{2022} {note}")));
    if !noted.is_empty() {
        lines.extend([String::new(), t("Noted").to_string()]);
        lines.extend(noted.iter().map(|note| format!("\u{2022} {note}")));
    }
    lines.join("\n") + "\n"
}

/// What a reader that panicked says: the payload's text when it is one.
fn stopped(panic: &(dyn Any + Send)) -> String {
    let why = panic.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| panic.downcast_ref::<String>().cloned());
    match why {
        Some(why) => format!("the Revit reader stopped on this file ({why})"),
        None => "the Revit reader stopped on this file".to_string(),
    }
}

/// An import under way: the file it reads, and where its answer comes from.
pub struct Job {
    pub file: String,
    answer: Receiver<Result<Imported, String>>,
}

impl Job {
    /// Starts reading `path` with `reader` on a thread of its own. The reader is hostile-input code: whatever it does, the job gets an answer.
    pub fn start(reader: Importer, path: &Path) -> Result<Job, String> {
        let file = file_name(path);
        let (send, answer) = channel();
        let path = path.to_path_buf();
        std::thread::Builder::new()
            .name("revit-import".into())
            .spawn(move || {
                let read = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| reader(&path))).unwrap_or_else(|p| Err(stopped(&*p)));
                let _ = send.send(read);
            })
            .map_err(|e| e.to_string())?;
        Ok(Job { file, answer })
    }

    /// The answer, once it has come; none while the file is still being read.
    pub fn poll(&self) -> Option<Result<Imported, String>> {
        match self.answer.try_recv() {
            Ok(answer) => Some(answer),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("the Revit reader stopped without an answer".to_string())),
        }
    }
}

/// What the window keeps of Revit files (`App::revit`).
#[derive(Default)]
pub struct State {
    /// What reads a Revit file: none until the program gives the window one (`App::use_revit`), so a test reads no real file.
    pub reader: Option<Importer>,
    /// The file being read.
    pub(crate) job: Option<Job>,
    /// A file to open once the window is up, as the command line names one.
    pub(crate) later: Option<PathBuf>,
    /// The last import's report as text, with the uid of the project it is about: it is offered only while that is the project open.
    pub(crate) report: Option<(u64, String)>,
}

#[cfg(test)]
mod tests;
