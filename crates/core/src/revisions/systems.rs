//! Revision systems: several lists of revisions in one project (Design, Tender, Construction), one of them current.
//!
//! A system is a library entry ([`crate::library::Kind::RevisionSystem`]); each revision is of one ([`super::Revision::system`]),
//! and [`Model::revision_system`] names the current one. Views, sheets, title blocks and schedules show the current one's
//! revisions, clouds and tags alone; the others keep theirs as they were. A revision's number counts among its own system's, so
//! switching changes no number.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{Revision, RevisionRef, line};
use crate::language::Language;
use crate::lines::DetailLine;
use crate::model::{MAX_TEXT, Model};

/// The system a project starts with, by its English name.
pub const MAIN: &str = bimcraft_i18n::msg!("Main");
/// The most systems a project has.
pub const MAX_SYSTEMS: usize = 100;

/// A revision system: its name is its library entry's, and its revisions say they are of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct System {}

/// The systems a project starts with, named in `language`.
pub fn systems(language: Language) -> BTreeMap<String, System> {
    [(main(language), System {})].into()
}

/// The name of the system a project starts with, in `language`.
pub fn main(language: Language) -> String {
    language.word(MAIN).to_string()
}

impl Model {
    /// Whether revision `r` is of the current system.
    pub fn is_current(&self, r: &Revision) -> bool {
        r.system == self.revision_system
    }

    /// The revisions of system `name`, each with its place in the project's list, in order.
    pub fn revisions_of<'a>(&'a self, name: &'a str) -> impl Iterator<Item = (usize, &'a Revision)> + 'a {
        self.revisions.iter().enumerate().filter(move |(_, r)| r.system == name)
    }

    /// The current system's revisions, each with its place in the project's list, in order.
    pub fn current_revisions(&self) -> impl Iterator<Item = (usize, &Revision)> {
        self.revisions_of(&self.revision_system)
    }

    /// The place from 1 of the revision at `index` of the project's list among its own system's.
    pub fn revision_sequence(&self, index: usize) -> usize {
        self.revisions.get(index).map_or(0, |r| self.revisions_of(&r.system).take_while(|(i, _)| *i <= index).count())
    }

    /// Whether cloud `l` is of the current system: one on no revision is of them all.
    pub fn cloud_is_current(&self, l: &DetailLine) -> bool {
        let of = l.revision.as_ref().and_then(RevisionRef::guid).and_then(|g| self.revision(g));
        of.is_none_or(|(_, r)| self.is_current(r))
    }

    /// A file from before the systems given the one a project starts with, every revision in it.
    pub(crate) fn revisions_in_one_system(&mut self) {
        if !self.revision_systems.is_empty() {
            return;
        }
        self.revision_systems = systems(self.language);
        self.revision_system = main(self.language);
        for r in &mut self.revisions {
            r.system.clone_from(&self.revision_system);
        }
    }

    /// What must hold of the systems: their names, one of them current, and every revision of one.
    pub(super) fn check_revision_systems(&self) -> Result<(), String> {
        if self.revision_systems.len() > MAX_SYSTEMS {
            return Err(format!("the project has {} revision systems; the most is {MAX_SYSTEMS}", self.revision_systems.len()));
        }
        for name in self.revision_systems.keys() {
            if name.trim().is_empty() {
                return Err(format!("a revision system's name is 1 to {MAX_TEXT} characters"));
            }
            line(&format!("revision system `{name}`"), "name", name)?;
        }
        if !self.revision_systems.contains_key(&self.revision_system) {
            return Err(format!("the current revision system, `{}`, isn't one of the project's", self.revision_system));
        }
        match self.revisions.iter().enumerate().find(|(_, r)| !self.revision_systems.contains_key(&r.system)) {
            Some((i, r)) => Err(format!("revision {} of the list: there's no revision system `{}`", i + 1, r.system)),
            None => Ok(()),
        }
    }
}
