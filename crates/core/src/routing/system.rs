//! What a run's type says of every run of it besides its size and its fittings: the system it is of, whose colour it is
//! drawn in, and a pipe's or a duct's insulation.
//!
//! The area: `docs/areas/routing.md` ("Systems and their colours", "Insulation").

use serde::{Deserialize, Serialize};

use super::Carrier;
use crate::model::{Component, Element, Id, Model, Run, RunType};

/// The thickest insulation a type may have, mm: a cap on input, not a rule of any code.
pub const MAX_INSULATION: f64 = 1000.0;

/// A pipe or duct type's insulation: its thickness round the run, mm, and its material (one of the library's; empty, none
/// named).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Insulation {
    pub thickness: f64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub material: String,
}

impl Insulation {
    /// Whether runs of `category` may be insulated: pipes and ducts.
    pub fn takes(category: &str) -> bool {
        matches!(Carrier::of(category), Some(Carrier::Pipe | Carrier::Duct))
    }

    /// What can't be the insulation of a type of `category` in `m`.
    pub fn check(&self, category: &str, m: &Model) -> Result<(), String> {
        if !Insulation::takes(category) {
            return Err(format!("a {category} type has no insulation: only a pipe or a duct type does"));
        }
        if !self.thickness.is_finite() || self.thickness <= 0.0 || self.thickness > MAX_INSULATION {
            return Err(format!("its insulation is over 0 and up to {MAX_INSULATION} mm thick, not {}", self.thickness));
        }
        if !self.material.is_empty() && !m.materials.contains_key(&self.material) {
            return Err(format!("its insulation's material `{}` isn't in the library; add it with `material`", self.material));
        }
        Ok(())
    }
}

impl Model {
    /// The system run `r` of `category` is of: its own where it names one (what a file it came from or a command said), else
    /// its type's. Empty, none.
    pub fn run_system<'a>(&'a self, category: &str, r: &'a Run) -> &'a str {
        if !r.system.is_empty() || Carrier::of(category).is_none() {
            return &r.system;
        }
        self.types.runs.get(category).and_then(|ts| ts.get(&r.type_name)).map_or("", |t| t.system.as_str())
    }

    /// The system run `e` is of ([`Model::run_system`], of its own category: an irrigation pipe's type is its category's, though
    /// it is a pipe to the solver). Empty, none, or it is no run.
    pub fn system_of<'a>(&'a self, e: &'a Element) -> &'a str {
        e.run().map_or("", |r| self.run_system(e.category(), r))
    }

    /// What a run of `category` and type `type_name` holds as its own system where it is of `system`: nothing where that is
    /// its type's, so that it follows the type when the type's changes.
    pub fn own_system(&self, category: &str, type_name: &str, system: &str) -> String {
        let types = self.types.runs.get(category).and_then(|ts| ts.get(type_name)).map_or("", |t| t.system.as_str());
        if system == types { String::new() } else { system.to_string() }
    }

    /// The system fitting `c` is of: the first run's it joins that has one.
    pub fn fitting_system<'a>(&'a self, c: &'a Component) -> Option<(Carrier, &'a str)> {
        c.fitting.as_ref()?.joins.iter().flatten().find_map(|g| {
            let e = self.elements.get(self.elements.id(*g)?)?;
            Some((super::preference::routed(e)?.0, self.system_of(e))).filter(|(_, s)| !s.is_empty())
        })
    }

    /// The colour element `e`, a routed run or a fitting between routed runs, is drawn in: its system's, where it has one and
    /// the codes give that system a colour. A view's Visibility/Graphics, filters and overrides come over it.
    pub fn system_colour(&self, e: &Element) -> Option<[u8; 3]> {
        let (carrier, system) = match e {
            Element::Component(c) => self.fitting_system(c)?,
            e => (super::preference::routed(e)?.0, self.system_of(e)),
        };
        self.systems(carrier).get(system)?.colour
    }

    /// [`Model::system_colour`] of element `id`.
    pub fn system_colour_of(&self, id: Id) -> Option<[u8; 3]> {
        self.system_colour(self.elements.get(id)?)
    }

    /// The insulation run `e` has round it: its type's.
    pub fn run_insulation(&self, e: &Element) -> Option<&Insulation> {
        self.run_type(e)?.insulation.as_ref().filter(|_| Insulation::takes(e.category()))
    }
}

impl Model {
    /// The insulation round fitting `c`: that of the first run it joins that has one.
    pub fn fitting_insulation<'a>(&'a self, c: &Component) -> Option<(Carrier, &'a Insulation)> {
        c.fitting.as_ref()?.joins.iter().flatten().find_map(|g| {
            let e = self.elements.get(self.elements.id(*g)?)?;
            Some((Carrier::of(e.category())?, self.run_insulation(e)?))
        })
    }
}

/// What can't be type `t` of `category` as it names its system and its insulation. Said as `who`.
pub(crate) fn check_type(who: &str, category: &str, t: &RunType, m: &Model) -> Result<(), String> {
    if !t.system.is_empty() && Carrier::of(category).is_none() {
        return Err(format!("{who}: only a pipe, duct, cable tray or conduit type has a system"));
    }
    t.insulation.as_ref().map_or(Ok(()), |i| i.check(category, m).map_err(|e| format!("{who}: {e}")))
}
