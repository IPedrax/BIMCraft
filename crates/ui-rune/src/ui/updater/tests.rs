//! The updater's banner and Settings rows, driven as a person drives them, headless, on the crate's fake network.

use std::sync::Arc;

use bimcraft_update::testing::{Fake, Scratch, release_json};
use bimcraft_update::{Handover, LATEST_URL, Target, Updater, Version};
use rune::{Env, Runtime};

use crate::app::App;
use crate::app::updater::Banner;
use crate::ui::view;

/// A window whose updater is of 0.4.0 and whose latest release is `tag`.
fn window(tag: &str) -> Runtime<App> {
    let mut app = App::sample();
    let net = Arc::new(Fake::default().answer(LATEST_URL, release_json(tag, None)));
    app.attach_updater(Updater::new(net, Version::new(0, 4, 0), None, || {}).inline(), None);
    let mut rt = Runtime::new(app, view, (1280.0, 800.0), Env::new(true, 1.0));
    for _ in 0..3 {
        rt.frame(0.0);
    }
    rt
}

fn settle(rt: &mut Runtime<App>) {
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
}

fn tap(rt: &mut Runtime<App>, key: &str) {
    settle(rt);
    let at = rt.find(key).unwrap_or_else(|| panic!("an element keyed {key}"));
    rt.pointer_down(at.0, at.1);
    rt.pointer_up(at.0, at.1);
    for _ in 0..2 {
        rt.frame(0.0);
    }
}

#[test]
fn the_banner_is_drawn_only_while_the_updater_has_something_to_say_and_its_buttons_answer() {
    let mut rt = window("v0.5.0");
    assert!(rt.find("updater-banner").is_none(), "checking is silent");
    rt.update(|s, _| {
        s.updater_check_now();
        s.poll_updater();
    });
    rt.frame(0.0);
    assert!(rt.find("updater-banner").is_some(), "a newer release is the banner");
    assert!(rt.find("updater-page").is_some() && rt.find("updater-update").is_none(), "this copy can't update itself: Download");
    tap(&mut rt, "updater-page");
    assert!(!rt.take_url_requests().is_empty(), "the release page is opened in the browser");
    tap(&mut rt, "updater-later");
    assert!(rt.find("updater-banner").is_none(), "Later hides it");
    rt.update(|s, _| {
        s.updater_check_now();
        s.poll_updater();
    });
    rt.frame(0.0);
    tap(&mut rt, "updater-skip");
    assert!(rt.find("updater-banner").is_none() && rt.state.updater_banner().is_none());
}

#[test]
fn settings_has_the_check_at_startup_and_a_check_now_where_there_is_an_updater() {
    let mut rt = window("v0.4.0");
    rt.update(|s, _| s.toggle_settings());
    rt.frame(0.0);
    assert!(rt.find("updater-startup").is_some() && rt.find("updater-now").is_some());
    tap(&mut rt, "updater-startup");
    assert_eq!(rt.state.updater_checks(), Some(false), "the box switches the check off");
    tap(&mut rt, "updater-now");
    rt.update(|s, _| {
        s.poll_updater();
    });
    assert_eq!(rt.state.message.as_deref(), Some("BIMCraft 0.4.0 is up to date."));

    // A window with no updater has no such rows.
    let mut bare = Runtime::new(App::sample(), view, (1280.0, 800.0), Env::new(true, 1.0));
    bare.update(|s, _| s.toggle_settings());
    for _ in 0..3 {
        bare.frame(0.0);
    }
    assert!(bare.find("updater-startup").is_none());
}

const INSTALLER: &[u8] = b"pretend this is an installer";

/// What each install was handed: the project to open again.
type Handed = Arc<std::sync::Mutex<Vec<Option<std::path::PathBuf>>>>;

/// An updater of 0.4.0 whose 0.5.0 is downloaded and checked, ready to install; the install writes down what it was given.
fn ready(scratch: &Scratch, handed: &Handed) -> Updater {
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

/// A window whose update is ready; `file` saves the project first (so it has a file), and `changed` makes a change after.
fn ready_window(scratch: &Scratch, handed: &Handed, file: bool, changed: bool) -> Runtime<App> {
    let mut app = App::sample();
    if file {
        assert!(app.save_as(scratch.0.join("house.bimc")), "{:?}", app.message);
    }
    app.attach_updater(ready(scratch, handed), None);
    if changed {
        let made = app.session.execute("wall", &serde_json::json!({"points": [[20000, 0], [22000, 0]]}));
        assert!(made.is_ok(), "{made:?}");
    }
    let mut rt = Runtime::new(app, view, (1280.0, 800.0), Env::new(true, 1.0));
    for _ in 0..3 {
        rt.frame(0.0);
    }
    rt
}

fn installs(handed: &Handed) -> usize {
    handed.lock().expect("the log").len()
}

#[test]
fn restart_and_install_is_one_tap_on_a_project_as_saved() {
    let scratch = Scratch::new("rune-ui-restart-clean");
    let handed = Handed::default();
    let mut rt = ready_window(&scratch, &handed, false, false);
    assert!(rt.find("updater-restart").is_some() && rt.find("updater-later").is_some(), "the update is ready");
    assert!(rt.find("updater-restart-anyway").is_none());
    tap(&mut rt, "updater-restart");
    assert_eq!(installs(&handed), 1, "the tap put the update in place");
    assert!(matches!(rt.state.updater_banner(), Some(Banner::Installing { .. })), "{:?}", rt.state.updater_banner());
    assert!(rt.find("updater-banner").is_some() && rt.find("updater-restart").is_none(), "the banner says it is installing");
}

#[test]
fn restart_and_install_asks_before_it_leaves_changes_and_its_buttons_answer() {
    let scratch = Scratch::new("rune-ui-restart-dirty");
    let handed = Handed::default();
    let mut rt = ready_window(&scratch, &handed, false, true);
    tap(&mut rt, "updater-restart");
    assert_eq!(installs(&handed), 0, "nothing is installed before the user says what to do with the changes");
    assert!(rt.find("updater-restart-anyway").is_some() && rt.find("updater-stay").is_some(), "the banner asks");
    assert!(rt.find("updater-save-restart").is_none(), "a project with no file has nothing to save to");
    tap(&mut rt, "updater-stay");
    assert!(rt.find("updater-restart").is_some() && rt.find("updater-stay").is_none(), "Cancel leaves the update ready");
    assert_eq!(installs(&handed), 0);
    tap(&mut rt, "updater-restart");
    tap(&mut rt, "updater-restart-anyway");
    assert_eq!(installs(&handed), 1, "restarted without saving");
    assert!(rt.state.dirty(), "the changes were left");
}

#[test]
fn save_and_restart_saves_the_projects_file_first_and_hands_it_to_the_new_copy() {
    let scratch = Scratch::new("rune-ui-restart-save");
    let handed = Handed::default();
    let mut rt = ready_window(&scratch, &handed, true, true);
    assert!(rt.state.dirty());
    tap(&mut rt, "updater-restart");
    assert!(rt.find("updater-save-restart").is_some(), "this project has a file to save to");
    tap(&mut rt, "updater-save-restart");
    assert!(!rt.state.dirty(), "saved");
    let log = handed.lock().expect("the log");
    assert_eq!(log.len(), 1, "and installed");
    assert_eq!(log[0].as_deref().and_then(|p| p.file_name()), Some(std::ffi::OsStr::new("house.bimc")), "with the project to open again");
}
