//! Slice 5: the document's dialogs, drawn. A dialog is a `Discipline` (`family/dialogs/`) held by the document, and the one widget that draws
//! the project's discipline dialogs draws it too (`ui/discipline.rs`, through `Route::Family`); this file adds the window's row of buttons
//! that open them (each is one method of `App`, `open_family_dialog`) and mounts the one that is open over the window.

use rune::tok::Theme;
use rune::{El, Tx, row};
use rune_kit::Kit;

use crate::app::App;
use crate::family::dialogs::Kind;
use crate::lang::t;
use crate::ui::discipline::{Route, Shown, shown};

use super::window::button;

/// The dialog open on the document shown, over the window.
pub fn layers(s: &App, k: &Kit, layer: &mut Vec<El>) {
    let Some(open) = s.families.active_doc().and_then(|d| d.dialogs.open.as_ref()) else { return };
    shown(&Shown { dialog: &*open.dialog, open: open.list, route: Route::Family }, k, layer);
}

/// A row of buttons, one for each dialog the document has.
pub fn bar(th: &Theme) -> El {
    let mut bar = row().key("family-dialogs").w_full().h(36.0).px(10.0).gap(8.0).center_y().fill(th.card);
    for kind in Kind::ALL {
        bar = bar.child(button(
            format!("family-dialog-{kind:?}").to_lowercase(),
            t(kind.label()).to_string(),
            false,
            th,
            move |s: &mut App, _: &mut Tx| {
                s.open_family_dialog(kind);
            },
        ));
    }
    bar
}
