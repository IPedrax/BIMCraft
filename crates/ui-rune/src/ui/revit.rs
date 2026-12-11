//! Revit files in the window's elements: the box held over it while a file is read (nothing under it can be touched, because the project that
//! comes in replaces this one), the poll that takes the answer, and what Open offers to pick. What they do is `app/revit.rs`.

use std::time::Duration;

use rune::{El, FileDialogOptions, Tx, row, text};
use rune_kit::{Dialog, Kit, Spinner};

use crate::app::App;
use crate::lang::{t, tf};

/// The box's width, points.
const WIDTH: f32 = 580.0;
/// How often the window looks for the answer while a file is read.
const EVERY: Duration = Duration::from_millis(100);

/// The box over the window while a Revit file is read: a spinner and the file's name. It has no way to close it, and Escape and a click outside
/// do nothing, because the file's answer replaces the project and is not to be missed.
pub fn dialog(s: &App, k: &Kit, layer: &mut Vec<El>) {
    let Some(file) = s.importing_file() else { return };
    let body =
        row().key("revit-import-row").w_full().padding(16.0).gap(12.0).center_y().child(Spinner::new().build(k)).child(
            text(tf("Opening a Revit file: {}", &[file])).key("revit-import-text").font(k.ty.ui).color(k.c.text_base).wrap().grow(1.0),
        );
    Dialog::new("revit-import", t("Opening").to_string()).width(WIDTH).fit().open(true).child(body).build(k, layer);
}

/// Every frame: the file named at the start is opened and the answer of a read is taken, and the window looks again soon while one is
/// being read. True when the project or the status changed, so the view runs again.
pub fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let changed = s.poll_revit();
    if s.importing() {
        tx.wake_after(EVERY);
    }
    changed
}

/// `options` as Open offers them: `.rvt` among the extensions when this build reads Revit files (a window with no reader says why when it
/// is given one), and a filter of families, which open in a document of their own.
pub fn for_open(mut options: FileDialogOptions) -> FileDialogOptions {
    if cfg!(feature = "rvt") {
        for (_, extensions) in &mut options.filters {
            extensions.push("rvt".to_string());
        }
    }
    options.filter(t("BIMCraft family"), &[bimcraft_core::files::FAMILY])
}

#[cfg(test)]
mod tests;
