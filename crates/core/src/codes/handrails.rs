//! The building codes' `handrails` section: how far a handrail runs on past its stair, how far one is in reach across a
//! stair's width, and how far it may stand out from its wall.

use super::{Discipline, Section};
use serde::{Deserialize, Serialize};

/// What a stair's handrails are held to, lengths in millimetres.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HandrailRules {
    /// How far one runs on, level, past the top riser.
    pub extension_top: f64,
    /// How far one runs on, at the stair's slope, past the bottom riser: so many treads' depth.
    pub extension_bottom_treads: f64,
    /// How far across a stair a handrail is in reach: one stands in the middle where the two sides' are not enough. 0 for no
    /// such rule.
    pub reach: f64,
    /// The least clear space between one and its wall, and the most the two take of the stair's width together, each side.
    pub wall_clearance: f64,
    pub projection_max: f64,
}

impl HandrailRules {
    /// How many handrails a stair `width` wide is due between those at its two sides, for nowhere to be out of reach.
    pub fn between(&self, width: f64) -> usize {
        if self.reach < 1.0 || !width.is_finite() {
            return 0;
        }
        // A hair over is no more than rounding.
        ((width - 0.5) / (2.0 * self.reach)).floor().clamp(0.0, 20.0) as usize
    }
}

impl Section for HandrailRules {
    const DISCIPLINE: Discipline = Discipline::Architectural;
    const KEY: &'static str = "handrails";
    fn check(&self) -> Result<(), String> {
        for (k, v, most) in [
            ("extension_top", self.extension_top, 3000.0),
            ("extension_bottom_treads", self.extension_bottom_treads, 10.0),
            ("reach", self.reach, 100_000.0),
            ("wall_clearance", self.wall_clearance, 1000.0),
            ("projection_max", self.projection_max, 1000.0),
        ] {
            if !v.is_finite() || !(0.0..=most).contains(&v) {
                return Err(format!("handrails: `{k}` is from 0 to {most}, not {v}"));
            }
        }
        Ok(())
    }
}
