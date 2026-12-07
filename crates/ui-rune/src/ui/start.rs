//! The Start dialog (Find: Start): New, Open, the sample house, the recent files and the templates New starts a project from. The state
//! and what each does are `app/start.rs`; this only draws. A file that will not open is said under the lists.

use rune::{El, FileDialogOptions, ScrollSpec, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, Dialog, Kit};

use crate::app::App;
use crate::lang::t;
use crate::recent;

/// The dialog's width, points.
const WIDTH: f32 = 520.0;

/// A list of files as one button each, under a heading; the button's key is `prefix-i`.
fn list(k: &Kit, heading: &str, prefix: &'static str, paths: &[std::path::PathBuf], removable: bool) -> Option<El> {
    if paths.is_empty() {
        return None;
    }
    let mut col =
        col().key(format!("{prefix}s")).w_full().gap(6.0).child(text(heading.to_string()).font(k.ty.caption()).color(k.c.text_muted));
    for (i, (path, label)) in paths.iter().zip(recent::labels(paths)).enumerate() {
        let path = path.clone();
        let open = Button::new(label)
            .on_press(move |s: &mut App| {
                s.start_open(&path);
            })
            .build(k)
            .key(format!("{prefix}-{i}"))
            .grow(1.0);
        // A template can be taken out of the list (its file stays); a recent file is the settings folder's own record.
        let mut line = row().key(format!("{prefix}-row-{i}")).w_full().gap(6.0).child(open);
        if removable {
            line = line.child(
                Button::new(t("Remove").to_string())
                    .on_press(move |s: &mut App| {
                        s.start_remove_template(i);
                    })
                    .build(k)
                    .key(format!("{prefix}-remove-{i}")),
            );
        }
        col = col.child(line);
    }
    Some(col)
}

/// Adds a template: the system's dialog asks for the file.
fn add_template(k: &Kit) -> El {
    Button::new(t("Add Template").to_string()).build(k).key("start-add-template").on_press_tx(|_: &mut App, tx: &mut Tx| {
        let options = FileDialogOptions { title: t("Add Template").to_string(), ..Default::default() }
            .filter("BIMCraft", &["bimt", "bimc", "bimcraft"]);
        tx.open_file(options, |s: &mut App, answer, _| match answer {
            Ok(Some(path)) => {
                s.start_add_template(&path);
            }
            Ok(None) => {}
            Err(why) => s.message = Some(why.to_string()),
        });
    })
}

/// New Family and Open Family, a row of their own under the project's: New Family lists the categories (`listing`: they are listed now),
/// and Open Family asks the system's dialog for a family file.
fn family_actions(k: &Kit, listing: bool) -> El {
    let new =
        Button::new(t("New Family").to_string()).on_press(move |s: &mut App| s.start_categories(!listing)).build(k).key("start-new-family");
    let open = Button::new(t("Open Family").to_string()).build(k).key("start-open-family").on_press_tx(|_: &mut App, tx: &mut Tx| {
        let options = FileDialogOptions { title: t("Open Family").to_string(), ..Default::default() }
            .filter(t("BIMCraft family"), &bimcraft_core::files::FAMILIES);
        tx.open_file(options, |s: &mut App, answer, _| match answer {
            Ok(Some(path)) => {
                s.start_open_family(&path);
            }
            Ok(None) => {}
            Err(why) => s.message = Some(why.to_string()),
        });
    });
    row().key("start-family-actions").w_full().gap(8.0).child(new).child(open)
}

/// One button for each category a New Family may be of.
fn categories(k: &Kit) -> El {
    let mut list =
        col().key("start-categories").w_full().gap(6.0).child(text(t("Category").to_string()).font(k.ty.caption()).color(k.c.text_muted));
    for (i, category) in crate::family::category::CATEGORIES.into_iter().enumerate() {
        list = list.child(
            Button::new(t(crate::family::category::label(category)).to_string())
                .on_press(move |s: &mut App| {
                    s.start_new_family(category);
                })
                .build(k)
                .key(format!("start-category-{i}"))
                .w_full(),
        );
    }
    list
}

/// The dialog's scrim and panel, when it is open.
pub fn dialog(s: &App, k: &Kit, layer: &mut Vec<El>) {
    let Some(d) = &s.dialogs.start else { return };
    let open = Button::new(t("Open").to_string()).build(k).key("start-open").on_press_tx(|_: &mut App, tx: &mut Tx| {
        let options = FileDialogOptions { title: t("Open").to_string(), ..Default::default() }
            .filter("BIMCraft", &["bimc", "bimcraft", "bimt", "ifc"]);
        tx.open_file(super::revit::for_open(options), |s: &mut App, answer, _| match answer {
            Ok(Some(path)) => {
                s.start_open(&path);
            }
            Ok(None) => {}
            Err(why) => s.message = Some(why.to_string()),
        });
    });
    let actions = row()
        .key("start-actions")
        .w_full()
        .gap(8.0)
        .child(
            Button::new(t("New").to_string())
                .variant(ButtonVariant::Submit)
                .on_press(|s: &mut App| {
                    s.start_new();
                })
                .build(k)
                .key("start-new"),
        )
        .child(open)
        .child(
            Button::new(t("Sample house").to_string())
                .on_press(|s: &mut App| {
                    s.start_sample();
                })
                .build(k)
                .key("start-sample"),
        );
    let mut rows = col().key("start-rows").w_full().padding(16.0).gap(14.0).child(actions).child(family_actions(k, d.categories));
    if d.categories {
        rows = rows.child(categories(k));
    }
    for lists in
        [list(k, t("Recent"), "recent", &d.recent, false), list(k, t("Templates"), "template", &d.templates, true)].into_iter().flatten()
    {
        rows = rows.child(lists);
    }
    rows = rows.child(add_template(k));
    let mut status = col().key("start-status").w_full().px(16.0).gap(8.0);
    if let Some(why) = &d.error {
        status = status.child(text(why.clone()).key("start-error").font(k.ty.ui).color(k.c.danger.fg).wrap().w_full());
    }
    let footer = row()
        .key("start-footer")
        .w_full()
        .padding(16.0)
        .gap(8.0)
        .justify_end()
        .child(Button::new(t("Close").to_string()).on_press(|s: &mut App| s.close_dialogs()).build(k).key("start-close"));
    Dialog::new("start", t("Start").to_string())
        .description(t("Start a project or open one").to_string())
        .width(WIDTH)
        .fit()
        .open(true)
        .on_close(|s: &mut App| s.close_dialogs())
        .child(rows.shrink().min_h(0.0).scroll(ScrollSpec::default()))
        .child(status)
        .child(footer)
        .build(k, layer);
}
