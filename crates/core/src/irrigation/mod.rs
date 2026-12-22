//! Irrigation on the Site tab, built on routing: irrigation pipes are runs of their own category of the routing carrier
//! `Pipe` (they join pipes and take their segments, routing preferences and fittings), which may follow the ground at a
//! constant depth ([`follow`]) and be drip lines whose every metre gives water ([`drip`]). Sprinklers and valves are
//! components of the Irrigation Sprinkler ([`head`], [`starters`], [`coverage`]) and Irrigation Valve categories, drawn in plan by
//! [`symbol`].
//!
//! The area: `docs/areas/irrigation.md`.

pub mod boxes;
pub mod check;
pub mod colours;
pub mod commands;
pub mod coverage;
pub mod drip;
pub mod follow;
pub mod head;
pub mod runtime;
pub mod stands;
pub mod starters;
pub mod symbol;
pub mod zones;

#[cfg(test)]
mod tests;

pub use drip::{Drip, DripLines};
pub use follow::Follow;
pub use head::{Head, Heads, Sector};

/// The category of irrigation pipes.
pub const PIPE: &str = "irrigationpipe";
