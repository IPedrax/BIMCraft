//! The family window's ribbon on `App` (slice 4; the table is `family/ribbon.rs`, the buttons `ui/family/panel/tabs.rs`): the tab shown,
//! and what a button does. The tools of the later slices come in at `family_tool`: a slice that builds one adds its id to `ribbon::WIRED`
//! and an arm here, and its button lights.

use crate::app::App;
use crate::family::ribbon::{Act, Tab};
use crate::lang::{t, tf};

impl App {
    /// A tab of the ribbon clicked.
    pub fn family_ribbon_tab(&mut self, tab: Tab) {
        if let Some(doc) = self.families.active_doc_mut() {
            doc.ribbon.show(tab);
        }
    }

    /// A button of the ribbon pressed; `label` is its words, for what is said of a tool that is not in this window yet. Save and Save As
    /// need the system's file dialog, so the window's own handler answers Save when the document has no file. True when it did something.
    pub fn family_act(&mut self, act: Act, label: &str) -> bool {
        let Some(id) = self.families.active else { return false };
        match act {
            Act::Select => self.family_escape(),
            Act::Properties => match self.families.active_doc_mut() {
                Some(doc) => {
                    doc.ribbon.properties = !doc.ribbon.properties;
                    true
                }
                None => false,
            },
            Act::Dialog(kind) => self.open_family_dialog(kind),
            Act::Manage(which) => {
                self.open_family_manage(which);
                true
            }
            Act::Save => self.save_family(id),
            Act::Favorites => self.add_family_to_favorites(id),
            Act::Load { close } => self.load_family(id, close),
            // The ribbon's selection delete leaves a connector or a nested instance alone; the browser's delete takes those.
            Act::Delete => self.family_delete() || self.family_browse_delete(),
            Act::Tool(tool) => self.family_tool(tool, label),
            Act::Never => false,
        }
    }

    /// A tool of a later slice, by its id. None is built yet: it says so in the status bar.
    pub fn family_tool(&mut self, _id: &'static str, label: &str) -> bool {
        self.message = Some(tf("{} is not in this window yet", &[t(label)]));
        false
    }
}
