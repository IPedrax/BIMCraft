//! Irrigation on the Site tab, built on routing: irrigation pipes are runs of their own category of the routing carrier
//! `Pipe` (they join pipes and take their segments, routing preferences and fittings), which may follow the ground at a
//! constant depth ([`follow`]) and be drip lines whose every metre gives water ([`drip`]). Sprinklers and valves are
//! components of the Irrigation Sprinkler and Irrigation Valve categories.
//!
//! The area: `docs/areas/irrigation.md`.

pub mod drip;
pub mod follow;

#[cfg(test)]
mod tests;

pub use drip::{Drip, DripLines};
pub use follow::Follow;

/// The category of irrigation pipes.
pub const PIPE: &str = "irrigationpipe";
