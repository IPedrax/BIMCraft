//! The building codes' `handrails` section: how far a handrail runs on past its stair, how far one is in reach across a
//! stair's width, and how far it may stand out from its wall.

use super::{Discipline, Section};
use crate::model::{PartShape, RailPart};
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
    /// How thick a round one is; and one of another shape, how far round it is and how wide at its widest. 0 for no such rule.
    #[serde(default)]
    pub grip_min: f64,
    #[serde(default)]
    pub grip_max: f64,
    #[serde(default)]
    pub perimeter_min: f64,
    #[serde(default)]
    pub perimeter_max: f64,
    #[serde(default)]
    pub across_max: f64,
    /// Whether one is due on both sides of a stair, and of a ramp that rises more than `ramp_rise`.
    #[serde(default)]
    pub both_sides: bool,
    #[serde(default)]
    pub ramp_rise: f64,
    /// Whether its ends turn back to a wall, a guard or the floor.
    #[serde(default)]
    pub returned: bool,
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

    /// Where the section of rail `r`, a profile's `shape` where it has one, is not one a hand closes on: the rule, how large it is,
    /// the rule's limit, and which size.
    pub fn grip(&self, r: &RailPart, shape: Option<&crate::railings::Section>) -> Vec<(&'static str, f64, f64, &'static str)> {
        let outside = |min: (&'static str, f64), max: (&'static str, f64), v: f64, what| {
            let low = (min.1 > 0.0 && v < min.1 - 0.05).then_some((min.0, v, min.1, what));
            low.or((max.1 > 0.0 && v > max.1 + 0.05).then_some((max.0, v, max.1, what)))
        };
        let (min, max) = (("grip_min", self.grip_min), ("grip_max", self.grip_max));
        let round = ("perimeter_min", self.perimeter_min);
        let most = ("perimeter_max", self.perimeter_max);
        let (long, wide) = match shape {
            None if r.shape == PartShape::Circle => return outside(min, max, r.width, "thick").into_iter().collect(),
            None => {
                let d = crate::railings::rail_depth(r);
                (2.0 * (r.width + d), r.width.max(d))
            }
            Some(s) => {
                // Its largest outline.
                let long = |q: &Vec<(f64, f64)>| {
                    q.iter().zip(q.iter().cycle().skip(1)).map(|(a, b)| (a.0 - b.0).hypot(a.1 - b.1)).sum::<f64>()
                };
                (s.rings.iter().map(long).fold(0.0, f64::max), s.width.max(crate::railings::rail_depth(r)))
            }
        };
        let across = outside(("", 0.0), ("across_max", self.across_max), wide, "at its widest");
        outside(round, most, long, "round").into_iter().chain(across).collect()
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
            ("grip_min", self.grip_min, 1000.0),
            ("grip_max", self.grip_max, 1000.0),
            ("perimeter_min", self.perimeter_min, 1000.0),
            ("perimeter_max", self.perimeter_max, 1000.0),
            ("across_max", self.across_max, 1000.0),
            ("ramp_rise", self.ramp_rise, 100_000.0),
        ] {
            if !v.is_finite() || !(0.0..=most).contains(&v) {
                return Err(format!("handrails: `{k}` is from 0 to {most}, not {v}"));
            }
        }
        Ok(())
    }
}
