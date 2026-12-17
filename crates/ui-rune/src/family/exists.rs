//! Revit's "Family Already Exists": a family loaded into the project under a name the project already has, defined otherwise, asks what
//! to do instead of merging silently. The answer is only the `family` command's `overwrite` (`version` or `version_and_values`; Cancel
//! keeps the project's), so what an agent passes and what the dialog picks are the same command. Not here yet, from egui's
//! `editor/exists.rs`: the questions about a shared family nested in the one loaded, and about dimensions that measure to nothing
//! (the core refuses such a load and its words are shown instead).

use super::docs::DocId;

/// How a family already in the project is overwritten, as the `family` command's `overwrite` names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overwrite {
    /// The definition replaced, the project's parameter values kept where they still fit.
    Version,
    /// The definition replaced, with the incoming parameter values.
    VersionAndValues,
}

impl Overwrite {
    pub fn name(self) -> &'static str {
        match self {
            Overwrite::Version => "version",
            Overwrite::VersionAndValues => "version_and_values",
        }
    }
}

/// A load waiting for the answer: document `doc`'s family `name`, and whether the document closes once it went in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asking {
    pub doc: DocId,
    pub name: String,
    pub close: bool,
}

/// What a closing document asks when it has changes that were not saved or loaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// Load into Project and Close.
    Load,
    /// Close Without Loading.
    Discard,
    Cancel,
}
