//! The swap banner on screen, headless: a reading given to the app, the banner read back and its Dismiss pressed.

use bimcraft_core::memory::Pressure;
use rune::{Env, Runtime};

use super::view;
use crate::app::App;

const GB: u64 = 1 << 30;

fn window() -> Runtime<App> {
    let mut rt = Runtime::new(App::sample(), view, (1280.0, 800.0), Env::new(true, 1.0));
    for _ in 0..3 {
        rt.frame(0.0);
    }
    rt
}

fn reading(swap_used: u64, available: u64) -> Option<Pressure> {
    Some(Pressure { swap_used, available, total: 16 * GB })
}

#[test]
fn the_banner_says_how_much_is_swapped_and_dismiss_takes_it_away() {
    let mut rt = window();
    assert!(rt.find("swap-banner").is_none(), "nothing is said while the machine is fine");
    rt.update(|s, _| {
        s.poll_swap_with(|| reading(GB, 8 * GB));
        s.tick(3.0);
        s.poll_swap_with(|| reading(2 * GB, GB));
    });
    for _ in 0..2 {
        rt.frame(0.0);
    }
    assert!(rt.find("swap-banner").is_some(), "the banner is up");
    let says = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("swap-says")).and_then(|e| e.text).unwrap_or_default();
    assert!(says.contains("out of memory") && says.contains("1.1 GB"), "{says}");
    let dismiss = rt.find("swap-dismiss").expect("a Dismiss button");
    rt.pointer_down(dismiss.0, dismiss.1);
    rt.pointer_up(dismiss.0, dismiss.1);
    for _ in 0..2 {
        rt.frame(0.0);
    }
    assert!(rt.find("swap-banner").is_none(), "Dismiss closes it");
}
