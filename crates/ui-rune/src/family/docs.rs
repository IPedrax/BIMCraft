//! The family documents open at once, as egui's tabs have them: any number, each with its own draft and history, one of them (or none:
//! the project) the window's. A document is never open twice (`of_family`, `of_file` find the one to bring forward). What finishes later
//! than it started (a file dialog answered, "Family Already Exists" answered) holds the `DocId` of the document that started it, and
//! does nothing if that one is closed meanwhile.

use std::path::{Path, PathBuf};

use bimcraft_core::model::Model;

use super::doc::FamilyDoc;
use super::exists::Asking;

/// Which family document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DocId(pub u32);

#[derive(Default)]
pub struct Families {
    docs: Vec<FamilyDoc>,
    /// The document the window shows; none: the project.
    pub active: Option<DocId>,
    next: u32,
    /// "Family Already Exists", waiting for its answer.
    pub asking: Option<Asking>,
    /// "Save changes to {family}?", waiting for its answer: the document being closed.
    pub closing: Option<DocId>,
    /// Where Add to Favorites writes; none: the user's own file (`favorites::default_path`). A test gives it a folder of its own.
    pub favorites: Option<PathBuf>,
}

impl Families {
    pub fn is_empty(&self) -> bool {
        self.docs.is_empty()
    }

    pub fn docs(&self) -> &[FamilyDoc] {
        &self.docs
    }

    pub fn get(&self, id: DocId) -> Option<&FamilyDoc> {
        self.docs.iter().find(|d| d.id == id)
    }

    pub fn get_mut(&mut self, id: DocId) -> Option<&mut FamilyDoc> {
        self.docs.iter_mut().find(|d| d.id == id)
    }

    /// The document the window shows.
    pub fn active_doc(&self) -> Option<&FamilyDoc> {
        self.get(self.active?)
    }

    pub fn active_doc_mut(&mut self) -> Option<&mut FamilyDoc> {
        let id = self.active?;
        self.get_mut(id)
    }

    /// Each open document's id and name: what Find lists.
    pub fn names(&self) -> Vec<(DocId, String)> {
        self.docs.iter().map(|d| (d.id, d.name())).collect()
    }

    /// Makes a document (given its id), adds it and shows it.
    pub fn open(&mut self, make: impl FnOnce(DocId) -> Result<FamilyDoc, String>) -> Result<DocId, String> {
        let id = DocId(self.next.saturating_add(1));
        let doc = make(id)?;
        self.next = id.0;
        self.docs.push(doc);
        self.active = Some(id);
        Ok(id)
    }

    /// The document of the project's family `name`, if it is open.
    pub fn of_family(&self, name: &str) -> Option<DocId> {
        self.docs.iter().find(|d| d.original.as_deref() == Some(name)).map(|d| d.id)
    }

    /// The document of the file at `path`, if it is open.
    pub fn of_file(&self, path: &Path) -> Option<DocId> {
        self.docs.iter().find(|d| d.path.as_deref() == Some(path)).map(|d| d.id)
    }

    /// Shows document `id`: false when it is not open.
    pub fn activate(&mut self, id: DocId) -> bool {
        let open = self.get(id).is_some();
        if open {
            self.active = Some(id);
        }
        open
    }

    /// Shows the project.
    pub fn show_project(&mut self) {
        self.active = None;
    }

    /// Closes document `id`, whatever it holds: the last one open comes forward when it was shown, else the project. What waited for it is dropped.
    pub fn remove(&mut self, id: DocId) {
        self.docs.retain(|d| d.id != id);
        if self.active == Some(id) {
            self.active = self.docs.last().map(|d| d.id);
        }
        if self.closing == Some(id) {
            self.closing = None;
        }
        if self.asking.as_ref().is_some_and(|a| a.doc == id) {
            self.asking = None;
        }
    }

    /// "Family1", "Family2" and so on: the first the project and the open documents do not use.
    pub fn next_name(&self, project: &Model) -> String {
        let used = |n: &str| project.families.contains_key(n) || self.docs.iter().any(|d| d.name() == n);
        (1u32..).map(|n| format!("Family{n}")).find(|n| !used(n)).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests;
