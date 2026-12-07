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

const INSTALLER: &[u8] = b"pretend this is an installer";

/// What each install was handed: the project to open again.
type Handed = Arc<std::sync::Mutex<Vec<Option<std::path::PathBuf>>>>;

/// An updater of 0.4.0 whose 0.5.0 is downloaded and checked, ready to install; the install is a stand-in that writes down what it was given.
fn ready(scratch: &Scratch, handed: &Handed) -> Updater {
    use bimcraft_update::{Handover, Target};
    let url = format!("https://github.com/IPedrax/BIMCraft/releases/download/v0.5.0/{}", Target::Windows.asset_name("0.5.0"));
    let net = Arc::new(Fake::default().answer(LATEST_URL, release_json("v0.5.0", Some(INSTALLER))).answer(&url, INSTALLER));
    let log = Arc::clone(handed);
    let mut u = Updater::new(net, Version::new(0, 4, 0), Some(scratch.0.join("update.json")), || {})
        .inline()
        .target(Some(Target::Windows))
        .in_folder(scratch.0.clone())
        .handing_over(move |job: &Handover| {
            log.lock().expect("the log").push(job.project.clone());
            Ok(())
        });
    u.check_at_startup();
    u.poll();
    u.update_now();
    u.poll();
    u
}

fn wall(app: &mut App) {
    let made = app.session.execute("wall", &serde_json::json!({"points": [[0, 0], [4000, 0]]}));
    assert!(made.is_ok(), "{made:?}");
}

#[test]
fn a_project_is_modified_from_its_first_change_until_it_is_saved_or_replaced() {
    let scratch = Scratch::new("rune-dirty");
    let project = scratch.0.join("house.bimc");
    let mut app = App::sample();
    assert!(!app.dirty(), "as opened");
    wall(&mut app);
    assert!(app.dirty());
    assert!(app.save_as(project.clone()), "{:?}", app.message);
    assert!(!app.dirty(), "saved");
    wall(&mut app);
    assert!(app.dirty());
    assert!(app.save() && !app.dirty(), "Save keeps the file it has");
    assert!(app.undo() && app.dirty(), "undoing is a change from the file");
    assert!(!app.start_new() && app.guard.asking.is_some(), "a new project over changes asks first");
    assert_eq!(app.answer_unsaved(crate::app::guard::Choice::Discard), crate::app::guard::Next::Nothing);
    assert!(!app.dirty(), "a new project is as opened");
    wall(&mut app);
    assert!(app.open_path(project) && !app.dirty(), "an opened project is as opened");
}

#[test]
fn restart_and_install_goes_at_once_on_a_project_that_is_as_saved_and_asks_on_one_that_is_not() {
    let scratch = Scratch::new("rune-restart-clean");
    let handed: Handed = Arc::default();
    let mut app = App::sample();
    app.attach_updater(ready(&scratch, &handed), None);
    assert!(matches!(app.updater_banner(), Some(Banner::Ready { .. })));
    app.updater_press(Press::Restart);
    assert_eq!(handed.lock().expect("the log").len(), 1, "installed");
    assert!(matches!(app.updater_banner(), Some(Banner::Installing { .. })));
    assert_eq!(app.poll_updater(), (true, true), "the window closes for the new version");

    let scratch = Scratch::new("rune-restart-dirty");
    let handed: Handed = Arc::default();
    let mut app = App::sample();
    app.attach_updater(ready(&scratch, &handed), None);
    wall(&mut app);
    app.updater_press(Press::Restart);
    assert!(handed.lock().expect("the log").is_empty(), "nothing is installed before the user says what to do with the changes");
    assert_eq!(
        app.updater_banner(),
        Some(Banner::Asking { version: "0.5.0".into(), can_save: false }),
        "an unsaved project has no file to save to"
    );
    app.updater_press(Press::SaveAndRestart);
    assert!(
        app.message.as_deref().is_some_and(|m| m.contains("Save As")) && handed.lock().expect("the log").is_empty(),
        "{:?}",
        app.message
    );
    app.updater_press(Press::Stay);
    assert!(matches!(app.updater_banner(), Some(Banner::Ready { .. })), "Cancel leaves the update ready");
    app.updater_press(Press::Restart);
    app.updater_press(Press::Later);
    assert!(app.updater_banner().is_none(), "Later hides the question with the offer");
}

#[test]
fn restart_without_saving_installs_and_save_and_restart_saves_the_projects_file_first() {
    let scratch = Scratch::new("rune-restart-save");
    let handed = Handed::default();
    let mut app = App::sample();
    app.attach_updater(ready(&scratch, &handed), None);
    wall(&mut app);
    app.updater_press(Press::Restart);
    app.updater_press(Press::RestartAnyway);
    assert_eq!(handed.lock().expect("the log").len(), 1, "installed with the changes left");

    let scratch = Scratch::new("rune-restart-saved");
    let (handed, project) = (Handed::default(), scratch.0.join("house.bimc"));
    let mut app = App::sample();
    assert!(app.save_as(project), "{:?}", app.message);
    app.attach_updater(ready(&scratch, &handed), None);
    wall(&mut app);
    assert!(app.dirty());
    app.updater_press(Press::Restart);
    assert_eq!(app.updater_banner(), Some(Banner::Asking { version: "0.5.0".into(), can_save: true }));
    app.updater_press(Press::SaveAndRestart);
    assert!(!app.dirty(), "saved");
    let log = handed.lock().expect("the log");
    assert_eq!(log.len(), 1, "and installed");
    assert_eq!(log[0].as_deref().and_then(|p| p.file_name()), Some(std::ffi::OsStr::new("house.bimc")), "with the project to open again");
}
