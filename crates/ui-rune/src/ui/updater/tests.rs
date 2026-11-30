//! The updater's banner and Settings rows, driven as a person drives them, headless, on the crate's fake network.

use std::sync::Arc;

use bimcraft_update::testing::{Fake, release_json};
use bimcraft_update::{LATEST_URL, Updater, Version};
use rune::{Env, Runtime};

use crate::app::App;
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
