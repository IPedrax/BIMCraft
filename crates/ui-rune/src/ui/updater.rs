//! The updater's banner under the top bar (a newer BIMCraft is out, coming down, ready, being put in place) and the rows Settings holds
//! for it: the check at startup, a check now, and the version the user skipped. A handler only calls a method of `App`
//! (`app/updater.rs`), which passes it on to `bimcraft-update`.

use rune::tok::{Theme, type_};
use rune::{El, Tx, row, text};
use rune_kit::{Button, ButtonVariant, Checkbox, Kit};

use crate::app::App;
use crate::app::updater::{Banner, Press};
use crate::lang::{t, tf};

/// The release page of the version on offer, opened in the system's browser.
fn page(s: &mut App, tx: &mut Tx) {
    if let Some(url) = s.updater_page() {
        let _ = tx.open_url(&url);
    }
}

fn button(k: &Kit, key: &'static str, label: &str, primary: bool, press: Press) -> El {
    let b = Button::new(label.to_string());
    let b = if primary { b.variant(ButtonVariant::Submit) } else { b };
    b.on_press(move |s: &mut App| s.updater_press(press)).build(k).key(key)
}

/// The banner, when the updater has something to say.
pub fn banner(s: &App, th: &Theme) -> Option<El> {
    let k = Kit::neutral(s.dark());
    let said = |words: String| text(words).font(type_::LABEL).color(th.text).wrap();
    let bar = row().key("updater-banner").w_full().padding(8.0).gap(8.0).center_y().fill(th.card);
    Some(match s.updater_banner()? {
        Banner::Available { version, current, installable } => {
            let offer = bar.child(said(tf("BIMCraft {} is available. You have {}.", &[&version, &current])));
            let go = if installable {
                button(&k, "updater-update", t("Update now"), true, Press::Update)
            } else {
                // This copy can't update itself: the release page is where to get it.
                Button::new(t("Download").to_string())
                    .variant(ButtonVariant::Submit)
                    .on_press_tx(|s: &mut App, tx: &mut Tx| page(s, tx))
                    .build(&k)
                    .key("updater-page")
            };
            offer
                .child(go)
                .child(button(&k, "updater-later", t("Later"), false, Press::Later))
                .child(button(&k, "updater-skip", t("Skip this version"), false, Press::Skip))
                .child(
                    Button::new(t("What's new").to_string())
                        .on_press_tx(|s: &mut App, tx: &mut Tx| page(s, tx))
                        .build(&k)
                        .key("updater-news"),
                )
        }
        Banner::Downloading { version, percent } => {
            bar.child(said(tf("Downloading BIMCraft {}…", &[&version]))).child(said(format!("{percent}%")).key("updater-percent"))
        }
        Banner::Ready { version } => bar
            .child(said(tf("BIMCraft {} is ready. It will close, update and start again.", &[&version])))
            .child(button(&k, "updater-restart", t("Restart and install"), true, Press::Restart))
            .child(button(&k, "updater-later", t("Later"), false, Press::Later)),
        Banner::Asking { version, can_save } => {
            let ask = bar.child(said(tf("BIMCraft {} is ready, and this project has changes that are not saved.", &[&version])));
            let ask = if can_save {
                ask.child(button(&k, "updater-save-restart", t("Save and restart"), true, Press::SaveAndRestart))
            } else {
                ask
            };
            ask.child(button(&k, "updater-restart-anyway", t("Restart without saving"), false, Press::RestartAnyway)).child(button(
                &k,
                "updater-stay",
                t("Cancel"),
                false,
                Press::Stay,
            ))
        }
        Banner::Installing { version } => bar.child(said(tf("Installing BIMCraft {}…", &[&version]))),
    })
}

/// Settings' rows for the updater: none in a window that has none.
pub fn settings_rows(s: &App, k: &Kit, th: &Theme) -> Vec<El> {
    let Some(on) = s.updater_checks() else { return Vec::new() };
    let mut rows = vec![
        Checkbox::new(on)
            .label(t("Check for updates at startup").to_string())
            .on_toggle(move |s: &mut App| s.set_updater_checks(!on))
            .build(k)
            .key("updater-startup"),
        Button::new(t("Check for Updates Now").to_string()).on_press(|s: &mut App| s.updater_check_now()).build(k).key("updater-now"),
    ];
    if let Some(version) = s.updater_skipped() {
        let said = tf("Skipping version {}: only a newer one is offered.", &[&version]);
        rows.push(text(said).key("updater-skipped").font(type_::LABEL).color(th.text_secondary).wrap());
    }
    rows
}

#[cfg(test)]
mod tests;
