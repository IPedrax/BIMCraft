//! The Family Editor's slice of `App` (the documents are `App::families`, the pure part `family/`, the window `ui/family/`): opening a
//! family (`open.rs`: Edit Family, New Family, Open Family), saving and loading it (`load.rs`: Save, Save As, Add to Favorites, Load into
//! Project with "Family Already Exists", closing and its question) and the document's own keys (`keys.rs`). A child of `app`, so it
//! reaches the private handlers (`run`, `exec`).

use rune::Tx;

use super::App;

mod adaptive;
mod dialog;
mod dims;
mod handles;
mod keys;
mod load;
mod open;
mod props;
mod ribbon;
mod scene;
mod sketch;
mod tools;
mod views;

#[cfg(test)]
mod tests;

impl App {
    /// Every frame: the view of the document shown is asked of its thread when it is not what was asked last, and the answer taken in. True
    /// when what is on screen changed; the window comes back in a frame while the thread works.
    pub fn poll_families(&mut self, tx: &mut Tx) -> bool {
        self.ask_family_view();
        self.ask_family_scene();
        let Some(doc) = self.families.active_doc_mut() else { return false };
        // Whether it is busy is read before the answer is taken: an answer is queued before the thread says it is through.
        let busy = doc.views.busy() || doc.scene.busy();
        let took = doc.views.poll() | doc.scene.poll();
        // What the thread staged is asked of the picture's thread now, not in a frame that may not come.
        if took {
            self.ask_family_scene();
        }
        let busy = busy || self.families.active_doc().is_some_and(|d| d.scene.busy());
        if busy {
            tx.wake_after(std::time::Duration::from_millis(16));
        }
        // Slice 4: the Properties panel and the ribbon's contextual tab follow the draft and the selection. Slice 7: what the dimensions and
        // the handles draw is worked out again when the view, the family or the selection changed.
        took | self.sync_family_props() | self.family_refresh()
    }
}
