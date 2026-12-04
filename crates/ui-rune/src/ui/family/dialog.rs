//! Slice 5: the document's dialogs, drawn. A dialog is a `Discipline` (`family/dialogs/`) held by the document, and the one widget that draws
//! the project's discipline dialogs draws it too (`ui/discipline.rs`, through `Route::Family`); this file mounts the one that is open over
//! the window. The buttons that open them (each is one method of `App`, `open_family_dialog`) are the ribbon's (`panel/tabs.rs`).

use rune::{El, text};
use rune_kit::Kit;

use crate::app::App;
use crate::ui::discipline::{Route, Shown, shown};

/// The dialog open on the document shown, over the window; and a project dialog opened from Manage, with its note.
pub fn layers(s: &App, k: &Kit, layer: &mut Vec<El>) {
    if let Some(open) = s.families.active_doc().and_then(|d| d.dialogs.open.as_ref()) {
        shown(&Shown { dialog: &*open.dialog, open: open.list, route: Route::Family }, k, layer);
    }
    crate::ui::dialog::layers(s, k, layer);
    if let Some(note) = s.family_manage_note() {
        layer.push(text(note).key("family-manage-note").font(k.ty.caption()).color(k.c.text_muted).inert().pin(
            Some(16.0),
            Some(8.0),
            None,
            None,
        ));
    }
}
