//! Slice 5: the document's dialogs, drawn. A dialog is a `Discipline` (`family/dialogs/`) held by the document, and the one widget that draws
//! the project's discipline dialogs draws it too (`ui/discipline.rs`, through `Route::Family`); this file adds the window's row of buttons
//! that open them (each is one method of `App`, `open_family_dialog`) and mounts the one that is open over the window.

use rune::tok::Theme;
use rune::{El, Tx, col, row, text};
use rune_kit::Kit;

use crate::app::App;
use crate::family::dialogs::{Kind, Manage};
use crate::lang::t;
use crate::ui::discipline::{Route, Shown, shown};

use super::window::button;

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

/// A row of buttons that open `kinds`, one each.
fn row_of(key: &str, kinds: &[Kind], th: &Theme) -> El {
    let mut bar = row().key(key.to_string()).w_full().h(36.0).px(10.0).gap(8.0).center_y().fill(th.card);
    for kind in kinds.iter().copied() {
        let id = format!("family-dialog-{kind:?}").to_lowercase();
        bar = bar.child(button(id, t(kind.label()).to_string(), false, th, move |s: &mut App, _: &mut Tx| {
            s.open_family_dialog(kind);
        }));
    }
    bar
}

/// The rows of buttons that open the document's dialogs: the family's own, then the selection's and Manage's.
pub fn bar(th: &Theme) -> El {
    let (first, second) = Kind::ALL.split_at(2);
    let mut manage = row_of("family-dialogs-more", second, th);
    for which in Manage::ALL {
        let id = format!("family-manage-{which:?}").to_lowercase();
        manage =
            manage.child(button(id, t(which.label()).to_string(), false, th, move |s: &mut App, _: &mut Tx| s.open_family_manage(which)));
    }
    col().key("family-dialogs-bars").w_full().child(row_of("family-dialogs", first, th)).child(manage)
}
