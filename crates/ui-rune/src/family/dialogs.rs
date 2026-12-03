//! Slice 5: the dialogs of a family document (Revit's Family Types, Family Category and Parameters, and, with the later modules, Visibility
//! Settings, Work Plane, Purge Unused, Filter, Select by ID and the Manage dialogs). Each is a [`Discipline`], the dialog described as data
//! (`discipline.rs`), so one widget draws it (`ui/discipline.rs`) and it is tested with no window: press, read the commands it made, read
//! the draft's family. A document holds the one dialog open (`Dialogs`), and a press runs through a `DocHost` (`app/family/dialog.rs`),
//! whose `family` command is the draft's own: every change a dialog makes is one command on the draft's private session, so Undo takes it
//! back. A dialog starts from a copy of the draft's family and keeps what is typed in its boxes until a button says so (egui's text
//! drafts, which Rune does not need elsewhere, live here as the boxes themselves).

use bimcraft_core::family::Family;
use bimcraft_core::units::Units;

use super::FamilyDoc;
use crate::discipline::{Discipline, Host};

mod category;
mod param;
mod types;

#[cfg(test)]
mod tests;

/// The most characters of a refusal a dialog shows.
pub(crate) const MAX_REFUSAL: usize = 2_000;

/// The dialogs a document has, and how its bar and Find name them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Revit's Family Types: the types, their parameters, formulas and locks.
    Types,
    /// Revit's Family Category and Parameters: the name, the category and the options.
    Category,
}

impl Kind {
    pub const ALL: [Kind; 2] = [Kind::Types, Kind::Category];

    /// Its name, in English.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Types => "Family Types",
            Kind::Category => "Family Category and Parameters",
        }
    }

    /// The dialog opened on the document: it starts from the draft's family as it is now, lengths shown in the project's `units`. Why
    /// not, in words.
    pub fn open(self, doc: &FamilyDoc, units: Units) -> Result<Box<dyn Discipline>, String> {
        match self {
            Kind::Types => types::Types::open(doc).map(|d| Box::new(d) as Box<dyn Discipline>),
            Kind::Category => category::Options::open(doc, units).map(|d| Box::new(d) as Box<dyn Discipline>),
        }
    }
}

/// A dialog open, and the list of it that is open (a `Cell::Pick`'s choices).
pub struct Open {
    pub dialog: Box<dyn Discipline>,
    pub list: Option<usize>,
}

/// What a document keeps of its dialogs: the one that is open.
#[derive(Default)]
pub struct Dialogs {
    pub open: Option<Open>,
}

impl Dialogs {
    /// A dialog is open: the document's keys are its.
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }
}

/// The family the draft holds now, as the host's model has it.
pub(crate) fn draft(host: &dyn Host) -> Option<Family> {
    host.model().families.values().next().cloned()
}

/// The family the draft holds now and its name.
pub(crate) fn draft_named(host: &dyn Host) -> Option<(String, Family)> {
    host.model().families.iter().next().map(|(name, family)| (name.clone(), family.clone()))
}
