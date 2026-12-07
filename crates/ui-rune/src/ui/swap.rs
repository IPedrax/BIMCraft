//! The banner under the top bar that says the machine has started to swap, with a Dismiss. What decides is `app/swap.rs`; a press only
//! calls its method.

use std::time::Duration;

use bimcraft_core::memory;
use rune::tok::{Theme, type_};
use rune::{El, Tx, row, text};
use rune_kit::{Button, Kit};

use crate::app::App;
use crate::lang::{t, tf};

/// The banner, while the machine is swapping and the user has not closed it.
pub fn banner(s: &App, th: &Theme) -> Option<El> {
    let grown = s.swap_banner()?;
    let k = Kit::neutral(s.dark());
    let said = tf(
        "This computer is out of memory and is using its disk instead ({} swapped): BIMCraft and other programs will be slow until memory is freed. Close other programs or views you don't need.",
        &[&memory::bytes(grown)],
    );
    Some(
        row()
            .key("swap-banner")
            .w_full()
            .padding(8.0)
            .gap(8.0)
            .center_y()
            .fill(th.card)
            .child(text(said).key("swap-says").font(type_::LABEL).color(k.c.danger.fg).wrap().grow(1.0))
            .child(Button::new(t("Dismiss").to_string()).on_press(|s: &mut App| s.swap_dismiss()).build(&k).key("swap-dismiss")),
    )
}

/// Every frame: the machine looked at when it is time, and the window asked back for the next look.
pub fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let (changed, due) = s.poll_swap();
    if let Some(due) = due {
        tx.wake_after(Duration::from_secs_f64(due.clamp(0.0, 60.0)));
    }
    changed
}
