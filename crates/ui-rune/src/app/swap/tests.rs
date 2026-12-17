//! The swap warning with no window: readings given by the test, the clock moved by hand.

use std::cell::Cell;

use bimcraft_core::memory::Pressure;

use crate::app::App;

const GB: u64 = 1 << 30;

/// A machine with 16 GB, `swap_used` of its swap in use and `available` of its memory free.
fn reading(swap_used: u64, available: u64) -> Option<Pressure> {
    Some(Pressure { swap_used, available, total: 16 * GB })
}

#[test]
fn the_banner_comes_when_the_machine_starts_to_swap_and_goes_when_it_stops() {
    let mut app = App::sample();
    // The first look is where the swap began: plenty of memory is free.
    assert_eq!(app.poll_swap_with(|| reading(GB, 8 * GB)), (false, Some(2.0)));
    assert!(app.swap_banner().is_none());

    // Looked at again only when it is due: the reading is not even taken in between.
    app.tick(1.0);
    let asked = Cell::new(0);
    let (changed, due) = app.poll_swap_with(|| {
        asked.set(asked.get() + 1);
        reading(2 * GB, GB)
    });
    assert_eq!((changed, due, asked.get()), (false, Some(1.0), 0));

    // A gigabyte more swap in use and a tenth of the memory free: it is swapping, and the banner says how much.
    app.tick(2.5);
    assert_eq!(app.poll_swap_with(|| reading(2 * GB, GB)), (true, Some(2.0)));
    assert_eq!(app.swap_banner(), Some(GB));

    // Dismiss closes it, and a machine that goes on swapping does not bring it back.
    app.swap_dismiss();
    assert!(app.swap_banner().is_none());
    app.tick(5.0);
    assert_eq!(app.poll_swap_with(|| reading(2 * GB, GB)), (false, Some(2.0)));
    assert!(app.swap_banner().is_none());

    // Well clear again: it is over. Swapping again after that is news, and the banner comes back though it was dismissed.
    app.tick(8.0);
    assert_eq!(app.poll_swap_with(|| reading(GB, 8 * GB)), (true, Some(2.0)));
    assert!(app.swapping.grown.is_none());
    app.tick(11.0);
    assert_eq!(app.poll_swap_with(|| reading(2 * GB, GB)), (true, Some(2.0)));
    assert_eq!(app.swap_banner(), Some(GB));
}

#[test]
fn a_machine_that_cannot_be_read_is_not_asked_again_until_something_else_wakes_the_window() {
    let mut app = App::sample();
    assert_eq!(app.poll_swap_with(|| None), (false, None));
    assert!(app.swap_banner().is_none());
    // And in a test no meter is installed, so the real reading is none too.
    app.tick(10.0);
    assert_eq!(app.poll_swap(), (false, None));
}
