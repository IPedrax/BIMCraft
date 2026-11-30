//! The updater through the app, with no window and no network: the crate's fake answers, and the updater does its work on the thread
//! that asks.

use std::sync::Arc;

use bimcraft_update::prefs::Prefs;
use bimcraft_update::testing::{Fake, Scratch, release_json};
use bimcraft_update::{LATEST_URL, Updater, Version};

use super::{Banner, Press};
use crate::app::App;

/// An updater of 0.4.0 whose latest release is `tag`, keeping its choices in `prefs`.
fn offer(tag: &str, prefs: Option<std::path::PathBuf>) -> Updater {
    let net = Arc::new(Fake::default().answer(LATEST_URL, release_json(tag, None)));
    Updater::new(net, Version::new(0, 4, 0), prefs, || {}).inline()
}

#[test]
fn a_window_with_no_updater_has_nothing_to_poll_say_or_press() {
    let mut app = App::sample();
    assert!(app.updater.is_none(), "a window starts with no updater, so no test phones home");
    assert_eq!(app.poll_updater(), (false, false));
    assert!(app.updater_banner().is_none() && app.updater_page().is_none() && app.updater_checks().is_none() && !app.updater_busy());
    app.updater_press(Press::Skip);
    app.updater_press(Press::Restart);
    app.set_updater_checks(false);
    app.updater_check_now();
    assert!(app.message.is_none() && app.updater_skipped().is_none());
}

#[test]
fn a_newer_release_is_offered_and_later_hides_it_and_skip_keeps_it_hidden() {
    let scratch = Scratch::new("rune-updater-skip");
    let prefs = scratch.0.join("update.json");
    let mut app = App::sample();
    app.attach_updater(offer("v0.5.0", Some(prefs.clone())), Some(prefs.clone()));
    assert!(app.updater_banner().is_none(), "checking is silent");
    app.updater_check_now();
    assert_eq!(app.poll_updater(), (true, false), "the banner changed, and no note was made for the status bar");
    assert!(app.message.is_none());
    // This copy has no install to replace, so the offer is the release page.
    let want = Banner::Available { version: "0.5.0".into(), current: "0.4.0".into(), installable: false };
    assert_eq!(app.updater_banner(), Some(want));
    assert!(app.updater_page().is_some_and(|p| p.contains("v0.5.0")), "{:?}", app.updater_page());

    app.updater_press(Press::Later);
    assert!(app.updater_banner().is_none());
    app.updater_check_now();
    app.poll_updater();
    assert!(app.updater_banner().is_some(), "Later only hides it for now");
    app.updater_press(Press::Skip);
    assert!(app.updater_banner().is_none() && app.message.is_none(), "{:?}", app.message);
    assert_eq!(app.updater_skipped().as_deref(), Some("0.5.0"));
    assert_eq!(Prefs::load(&prefs).skip.map(|v| v.to_string()).as_deref(), Some("0.5.0"), "the file keeps it");
    // Pressing a button the state has no use for does nothing.
    app.updater_press(Press::Restart);
    app.updater_press(Press::Update);
    assert!(app.updater_banner().is_none());
}

#[test]
fn a_check_that_finds_nothing_or_fails_says_so_in_the_status_bar() {
    let mut app = App::sample();
    app.attach_updater(offer("v0.4.0", None), None);
    app.updater_check_now();
    assert_eq!(app.poll_updater(), (true, false));
    assert_eq!(app.message.as_deref(), Some("BIMCraft 0.4.0 is up to date."));
    assert!(app.updater_banner().is_none());

    let mut app = App::sample();
    let net = Arc::new(Fake::default().fail(LATEST_URL, "no route"));
    app.attach_updater(Updater::new(net, Version::new(0, 4, 0), None, || {}).inline(), None);
    app.updater_check_now();
    assert_eq!(app.poll_updater(), (true, false));
    assert!(
        app.message.as_deref().is_some_and(|m| m.starts_with("Couldn't check for updates") && m.contains("no route")),
        "{:?}",
        app.message
    );
}

#[test]
fn the_check_at_startup_is_switched_in_settings_and_kept() {
    let scratch = Scratch::new("rune-updater-check");
    let prefs = scratch.0.join("update.json");
    let mut app = App::sample();
    app.attach_updater(offer("v0.5.0", Some(prefs.clone())), Some(prefs.clone()));
    assert_eq!(app.updater_checks(), Some(true), "on until the user turns it off");
    app.set_updater_checks(false);
    assert_eq!(app.updater_checks(), Some(false));
    assert!(!Prefs::load(&prefs).check, "kept in the user's own file");
    app.set_updater_checks(true);
    assert!(Prefs::load(&prefs).check);
    assert!(!app.updater_busy(), "an inline check is over when it was asked for");
}
