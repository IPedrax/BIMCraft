//! Opening a family document: Edit Family on a family of the project, New Family of a category, Open Family from a file. A family is
//! never open twice: asking for one that is open brings its document forward.

use std::path::Path;
use std::sync::Arc;

use bimcraft_core::family::Category;

use crate::app::App;
use crate::family::{DocId, FamilyDoc};

impl App {
    /// Makes a document, shows it and closes the dialogs; a refusal is kept for the status bar.
    fn open_family_doc(&mut self, make: impl FnOnce(DocId) -> Result<FamilyDoc, String>) -> bool {
        match self.families.open(make) {
            Ok(_) => {
                self.message = None;
                self.dialogs.clear();
                true
            }
            Err(why) => {
                self.message = Some(why);
                false
            }
        }
    }

    /// Edit Family on the project's family `name`: its document, the one open brought forward if it is.
    pub fn edit_family(&mut self, name: &str) -> bool {
        if let Some(id) = self.families.of_family(name) {
            return self.show_family(id);
        }
        let base = Arc::clone(&self.session.model);
        self.open_family_doc(|id| FamilyDoc::from_project(id, &base, name))
    }

    /// Edit Family on the family of what is selected (the first that is of a family the project has).
    pub fn edit_selected_family(&mut self) -> bool {
        let m = &self.session.model;
        let name = self
            .selection
            .iter()
            .filter_map(|id| m.elements.get(*id)?.family())
            .map(|(family, _)| family.to_string())
            .find(|family| m.families.contains_key(family.as_str()));
        match name {
            Some(name) => {
                let opened = self.edit_family(&name);
                // An adaptive family's document remembers the instance it was opened on, for Replay Instance (slice 9).
                if opened {
                    self.family_remember_instance();
                }
                opened
            }
            None => false,
        }
    }

    /// New Family of `category`: a blank one named "Family1", "Family2" and so on.
    pub fn new_family(&mut self, category: Category) -> bool {
        let base = Arc::clone(&self.session.model);
        let name = self.families.next_name(&base);
        self.open_family_doc(|id| FamilyDoc::blank(id, &base, category, &name))
    }

    /// Open Family: the family in the file at `path`, in a document; the project is left as it is. A file that is not a family says why.
    pub fn open_family_file(&mut self, path: &Path) -> bool {
        if let Some(id) = self.families.of_file(path) {
            return self.show_family(id);
        }
        let base = Arc::clone(&self.session.model);
        self.open_family_doc(|id| FamilyDoc::from_file(id, &base, path))
    }

    /// Shows document `id` (Find, the strip): false when it is not open.
    pub fn show_family(&mut self, id: DocId) -> bool {
        self.dialogs.clear();
        self.families.activate(id)
    }

    /// Shows the project again (the strip's first tab); the documents stay open.
    pub fn show_project(&mut self) {
        self.families.show_project();
    }
}
