//! The Family Editor's slice of `App` (the documents are `App::families`, the pure part `family/`, the window `ui/family/`): opening a
//! family (`open.rs`: Edit Family, New Family, Open Family), saving and loading it (`load.rs`: Save, Save As, Add to Favorites, Load into
//! Project with "Family Already Exists", closing and its question) and the document's own keys (`keys.rs`). A child of `app`, so it
//! reaches the private handlers (`run`, `exec`).

use rune::Tx;

use super::App;

mod keys;
mod load;
mod open;

#[cfg(test)]
mod tests;

impl App {
    /// Every frame: what the documents wait for, and whether the window has something new to show. Nothing yet: the plans' worker
    /// (slice 2) and the {3D} view's (slice 3) are polled here, so the window's poll never changes again for them.
    pub fn poll_families(&mut self, _tx: &mut Tx) -> bool {
        false
    }
}
