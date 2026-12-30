//! Routing: what pipes, ducts, cable trays and conduits share. Each is a carrier ([`Carrier`]) whose runs come in the
//! sizes of a segment and belong to a system ([`settings`]: sections of the building codes, so the Building Codes window
//! defines them), whose type may carry a routing preference ([`preference`]: the segments it takes sizes from and, from
//! R-3, the fittings it joins with), and whose ends and connectors are kept in an index brought up to date by what each
//! command changed ([`ports`]), so whatever is worked out at a joint costs what is near the edit, never the building. The
//! graph of one carrier's runs and connectors ([`graph`]) is what the `network` command answers with.
//!
//! The area: `docs/areas/routing.md`.

pub mod astar;
pub mod carriers;
pub mod contract;
pub mod display;
pub mod draw;
pub mod dwv;
pub mod exchange;
pub mod fitting;
pub mod graph;
pub mod layout;
pub mod offered;
pub mod ports;
pub mod preference;
pub mod settings;
pub(crate) mod shape;
pub mod sizing;
pub mod slope;
pub mod solve;
pub mod starters;
pub mod system;
pub mod tools;

#[cfg(test)]
mod carrier_tests;
#[cfg(test)]
mod contract_tests;
#[cfg(test)]
mod display_tests;
#[cfg(test)]
mod exchange_tests;
#[cfg(test)]
mod pipe_layer_tests;
#[cfg(test)]
mod route_tests;
#[cfg(test)]
mod solver_tests;
#[cfg(test)]
mod starter_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tools_tests;

use serde::{Deserialize, Serialize};

pub use contract::{FittingRole, Part, TrayOrientation};
pub use fitting::FittingOf;
pub use preference::{FittingRule, Junction, RoutingPreference, RunSection, SegmentRange, Size, When};
pub use settings::{RoundSize, Segment, SystemDef};
pub use system::Insulation;

use crate::codes::Discipline;

/// The schedule categories of fittings, of irrigation's heads and valves and of hangers: components, each of its family's
/// category.
pub const FITTING_CATEGORIES: [&str; 7] =
    ["pipefitting", "ductfitting", "cabletrayfitting", "conduitfitting", "irrigationsprinkler", "irrigationvalve", "hanger"];

/// What a run carries along it: the four kinds of run that route.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Carrier {
    Pipe,
    Duct,
    #[serde(rename = "cabletray")]
    CableTray,
    Conduit,
}

impl Carrier {
    pub const ALL: [Carrier; 4] = [Carrier::Pipe, Carrier::Duct, Carrier::CableTray, Carrier::Conduit];

    /// The carrier of run category `category` (`pipe` and `irrigationpipe`, `duct`, `cabletray`, `conduit`); none for another.
    pub fn of(category: &str) -> Option<Carrier> {
        // An irrigation pipe is a pipe of a category of its own.
        if category == crate::irrigation::PIPE {
            return Some(Carrier::Pipe);
        }
        Carrier::ALL.into_iter().find(|c| c.category() == category)
    }

    /// The run category a run of it of type `type_name` is: a pipe's type that only irrigation pipes have makes an
    /// irrigation pipe; else its own (`category`).
    pub fn run_category(self, m: &crate::model::Model, type_name: &str) -> &'static str {
        let has = |cat: &str| m.types.runs.get(cat).is_some_and(|t| t.contains_key(type_name));
        if self == Carrier::Pipe && !has("pipe") && has(crate::irrigation::PIPE) {
            return crate::irrigation::PIPE;
        }
        self.category()
    }

    /// What one of its runs is called in a message: `pipe`, `duct`, `cable tray`, `conduit`.
    pub fn noun(self) -> &'static str {
        match self {
            Carrier::Pipe => "pipe",
            Carrier::Duct => "duct",
            Carrier::CableTray => "cable tray",
            Carrier::Conduit => "conduit",
        }
    }

    /// Its run category, as `Element::category` names it.
    pub fn category(self) -> &'static str {
        match self {
            Carrier::Pipe => "pipe",
            Carrier::Duct => "duct",
            Carrier::CableTray => "cabletray",
            Carrier::Conduit => "conduit",
        }
    }

    /// The discipline whose code defines its segments and systems: Revit's Mechanical Settings hold pipes' and ducts',
    /// its Electrical Settings trays' and conduits'.
    pub fn discipline(self) -> Discipline {
        match self {
            Carrier::Pipe => Discipline::Plumbing,
            Carrier::Duct => Discipline::Mechanical,
            Carrier::CableTray | Carrier::Conduit => Discipline::Electrical,
        }
    }

    /// The code's section of its segments.
    pub fn segments_key(self) -> &'static str {
        match self {
            Carrier::Pipe => "pipe_segments",
            Carrier::Duct => "duct_segments",
            Carrier::CableTray => "cable_tray_segments",
            Carrier::Conduit => "conduit_segments",
        }
    }

    /// The code's section of its systems.
    pub fn systems_key(self) -> &'static str {
        match self {
            Carrier::Pipe => "pipe_systems",
            Carrier::Duct => "duct_systems",
            Carrier::CableTray => "cable_tray_systems",
            Carrier::Conduit => "conduit_systems",
        }
    }

    /// What a system of it may be classified as: what fittings' rules and checks go by (a sanitary tee only on a drain).
    pub fn classifications(self) -> &'static [&'static str] {
        match self {
            Carrier::Pipe => &[
                "cold",
                "hot",
                "recirculation",
                "waste",
                "vent",
                "storm",
                "gas",
                "fire",
                "irrigation",
                "hydronic_supply",
                "hydronic_return",
                "other",
            ],
            Carrier::Duct => &["supply_air", "return_air", "exhaust_air", "outside_air", "other"],
            Carrier::CableTray | Carrier::Conduit => &["power", "lighting", "data", "control", "emergency", "other"],
        }
    }
}

/// Every section of the codes that routing reads, by discipline and key: the window lists them first in their tab.
pub fn section_keys() -> impl Iterator<Item = (Discipline, &'static str)> {
    Carrier::ALL.into_iter().flat_map(|c| [(c.discipline(), c.segments_key()), (c.discipline(), c.systems_key())])
}
