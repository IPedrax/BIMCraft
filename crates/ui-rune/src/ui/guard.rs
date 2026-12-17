//! The guard's windows and the hooks the window gives Rune: "Save changes to {name}?" and "Recovery copy found" as the kit's dialogs
//! (mounted in the root's layer like the others), what a close, a macOS Quit and a file from the system ask (`app/guard.rs` decides), and
//! the frame's poll for recovery copies, the swap banner and a close that waited. A handler only calls a method of `App`; a Save, a Don't
//! Save and a Save As do the closing here, because only a handler has the `Tx`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use bimcraft_i18n::msg;
use rune::{CloseResponse, El, FileDialogOptions, QuitResponse, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, Dialog, Kit};

use crate::app::App;
use crate::app::guard::{Choice, Next};
use crate::lang::{t, tf};

/// The question's width and the recovery window's, points.
const ASK: f32 = 580.0;
const RECOVER: f32 = 520.0;

fn note(k: &Kit, key: &'static str, words: String) -> El {
    text(words).key(key).font(k.ty.ui).color(k.c.text_base).wrap().w_full()
}

fn faint(k: &Kit, key: &'static str, words: String) -> El {
    text(words).key(key).font(k.ty.ui).color(k.c.text_muted).wrap().w_full()
}

/// What an answer left for the window: closing it, or asking where to save first (a cancelled Save As closes nothing).
fn follow(next: Next, tx: &mut Tx) {
    match next {
        Next::Nothing => {}
        Next::Close => tx.close_window(),
        Next::SaveAs(pending) => {
            let options = FileDialogOptions { file_name: Some("Project.bimc".into()), ..super::topbar::project_files(t("Save")) };
            tx.save_file(options, move |s: &mut App, answer, tx| match answer {
                Ok(Some(path)) => follow(s.saved_as_then(pending, path), tx),
                Ok(None) => {}
                Err(why) => s.message = Some(why.to_string()),
            });
        }
    }
}

fn answer(k: &Kit, key: &'static str, label: &str, variant: ButtonVariant, choice: Choice) -> El {
    Button::new(label.to_string())
        .variant(variant)
        .on_press_tx(move |s: &mut App, tx: &mut Tx| {
            let next = s.answer_unsaved(choice);
            follow(next, tx);
        })
        .build(k)
        .key(key)
}

/// "Save changes to {name}?": Save, Don't Save or Cancel (Escape is Cancel).
fn unsaved(s: &App, k: &Kit, layer: &mut Vec<El>) {
    let body = col().key("unsaved-rows").w_full().padding(16.0).gap(10.0).child(note(
        k,
        "unsaved-says",
        t("If you don't, the changes since it was last saved are lost.").to_string(),
    ));
    let footer = row()
        .key("unsaved-footer")
        .w_full()
        .padding(16.0)
        .gap(8.0)
        .justify_end()
        .child(answer(k, "unsaved-discard", t(msg!("Don't Save")), ButtonVariant::Neutral, Choice::Discard))
        .child(answer(k, "unsaved-cancel", t("Cancel"), ButtonVariant::Neutral, Choice::Cancel))
        .child(answer(k, "unsaved-save", t("Save"), ButtonVariant::Submit, Choice::Save));
    Dialog::new("unsaved", tf("Save changes to {}?", &[&s.session.model.name]))
        .width(ASK)
        .fit()
        .open(true)
        .click_outside(false)
        .close_button(false)
        .on_close(|s: &mut App| {
            s.answer_unsaved(Choice::Cancel);
        })
        .child(body)
        .child(footer)
        .build(k, layer);
}

fn choice(k: &Kit, key: &'static str, label: &str, variant: ButtonVariant, press: fn(&mut App)) -> El {
    Button::new(label.to_string()).variant(variant).on_press(press).build(k).key(key)
}

/// "Recovery copy found": the first copy, and Recover, Discard or Postpone (Escape postpones).
fn recovery(s: &App, k: &Kit, layer: &mut Vec<El>) {
    let Some(backup) = s.autosave.candidates.first() else { return };
    let name = backup
        .project
        .as_deref()
        .and_then(Path::file_name)
        .map_or_else(|| t("Untitled project").to_string(), |n| n.to_string_lossy().into_owned());
    let mut rows = col()
        .key("recover-rows")
        .w_full()
        .padding(16.0)
        .gap(10.0)
        .child(note(k, "recover-name", name))
        .child(note(
            k,
            "recover-says",
            t("Recover opens the backup as unsaved work. Discard deletes it. Postpone keeps it for later without replacing it.")
                .to_string(),
        ))
        .child(faint(k, "recover-path", backup.path.to_string_lossy().into_owned()));
    if let Some(why) = &s.autosave.recovery_error {
        rows = rows.child(text(why.clone()).key("recover-error").font(k.ty.ui).color(k.c.danger.fg).wrap().w_full());
    }
    let footer = row()
        .key("recover-footer")
        .w_full()
        .padding(16.0)
        .gap(8.0)
        .justify_end()
        .child(choice(k, "recover-discard", t(msg!("Discard")), ButtonVariant::Neutral, App::recovery_discard))
        .child(choice(k, "recover-postpone", t(msg!("Postpone")), ButtonVariant::Neutral, App::recovery_postpone))
        .child(choice(k, "recover-recover", t(msg!("Recover")), ButtonVariant::Submit, App::recovery_recover));
    Dialog::new("recover", t("Recovery copy found").to_string())
        .width(RECOVER)
        .fit()
        .open(true)
        .click_outside(false)
        .close_button(false)
        .on_close(|s: &mut App| s.recovery_postpone())
        .child(rows)
        .child(footer)
        .build(k, layer);
}

/// What the guard has on screen, over the whole window: the question about unsaved changes, else a recovery copy waiting for an answer.
pub fn layers(s: &App, layer: &mut Vec<El>) {
    if !s.guard_asking() {
        return;
    }
    let k = Kit::neutral(s.dark());
    if s.guard.asking.is_some() {
        unsaved(s, &k, layer);
    } else {
        recovery(s, &k, layer);
    }
}

/// The window was asked to close (the close button, Alt+F4): at once when nothing is unsaved, else the question, and the window stays.
pub fn close_request(s: &mut App, _: &mut Tx) -> CloseResponse {
    if s.close_asked() { CloseResponse::Close } else { CloseResponse::Defer }
}

/// The macOS Dock's Quit (and logout or shutdown): asked as a close is. Windows and Linux never call it.
pub fn quit_request(s: &mut App, _: &mut Tx) -> QuitResponse {
    if s.close_asked() { QuitResponse::Quit } else { QuitResponse::Defer }
}

/// The window is closing, by whatever way: the recovery copy goes unless it holds changes nobody gave up.
pub fn closed(s: &mut App, _: &mut Tx) {
    s.autosave_exit();
}

/// Files the system opened with the app (macOS Finder, Open With, the Dock; Linux's `%U`): the last opens, asking first about changes.
pub fn open_files(s: &mut App, paths: &[PathBuf], _: &mut Tx) {
    s.open_requested(paths);
}

/// Files dropped anywhere on the window open as ones the system asked for. A drop over the Assistant's panel is that panel's: it is the
/// innermost target, so the root is not asked.
pub fn drops(root: El) -> El {
    root.on_drop_files(|s: &mut App, files: &[PathBuf], _: &mut Tx| s.open_requested(files))
}

/// Every frame: the recovery copies' worker and timer, the swap banner, and a close that waited for a family document's answer.
pub fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let (copies, due) = s.poll_autosave();
    if let Some(due) = due {
        tx.wake_after(Duration::from_secs_f64(due));
    }
    let (waited, close) = s.guard_poll();
    if close {
        tx.close_window();
    }
    let swapped = super::swap::poll(s, tx);
    copies || waited || swapped
}
