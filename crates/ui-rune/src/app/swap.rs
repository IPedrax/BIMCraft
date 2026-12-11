//! The warning that the machine has started to swap: memory ran short and the system is paging to disk (swap on Linux and macOS, the
//! pagefile on Windows), so everything is slower until memory is freed. The core decides (`bimcraft_core::memory::SwapWatch`, fed by the
//! meter `main` installs); this samples the machine every few seconds, as egui's `swap.rs` does, and `ui/swap.rs` shows a banner while it lasts.

use bimcraft_core::memory::{self, Pressure, Swap, SwapWatch};

use super::App;

/// How often the machine's memory is looked at, seconds.
const EVERY: f64 = 2.0;

#[derive(Default)]
pub struct Swapping {
    watch: SwapWatch,
    /// The window's clock when the machine was last looked at.
    last: Option<f64>,
    /// How much more swap was in use when it began, bytes: the banner is up while this is set and the user has not closed it.
    pub grown: Option<u64>,
    pub dismissed: bool,
}

impl App {
    /// Looks at the machine's memory, every [`EVERY`] seconds at most. True when the banner changed; and the seconds until the window should
    /// look again (a swap that begins while the window idles is still seen), none when the machine cannot be read (no meter is installed).
    pub fn poll_swap(&mut self) -> (bool, Option<f64>) {
        self.poll_swap_with(memory::pressure)
    }

    /// [`poll_swap`](Self::poll_swap) with the reading given, which a test gives.
    pub fn poll_swap_with(&mut self, read: impl FnOnce() -> Option<Pressure>) -> (bool, Option<f64>) {
        let now = self.now;
        let s = &mut self.swapping;
        if let Some(last) = s.last
            && now - last < EVERY
        {
            return (false, Some(EVERY - (now - last)));
        }
        s.last = Some(now);
        let Some(p) = read() else { return (false, None) };
        let before = (s.grown, s.dismissed);
        match s.watch.sample(p) {
            Some(Swap::Began(grown)) => (s.grown, s.dismissed) = (Some(grown), false),
            Some(Swap::Ended) => s.grown = None,
            None => {}
        }
        (before != (s.grown, s.dismissed), Some(EVERY))
    }

    /// How much swap is in use over where it began, while the banner is to be shown.
    pub fn swap_banner(&self) -> Option<u64> {
        self.swapping.grown.filter(|_| !self.swapping.dismissed)
    }

    /// The user closed the banner: it stays closed until the machine begins to swap again.
    pub fn swap_dismiss(&mut self) {
        self.swapping.dismissed = true;
    }
}

#[cfg(test)]
mod tests;
