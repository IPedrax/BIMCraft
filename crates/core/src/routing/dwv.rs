//! The pipe layer's rules from the plumbing code (R-7): which fittings a drain may change direction with, by what it
//! carries and whether the flow goes from horizontal to vertical or the other way (`fittings_by_orientation`, IPC Table
//! 706.3, NBR 8160 where it differs), and the least slope a drain falls at by its size (`pipe_slopes`). Both are sections
//! of the plumbing code, so the numbers are data with their sources; this module holds only how they are read.
//!
//! A pipe is horizontal where its line makes less than the code's angle (`horizontal_under`, 45° in both codes) with the
//! horizontal, and vertical otherwise: a drain falling at 2 % is horizontal.

use serde::{Deserialize, Serialize};

use super::contract::Part;

/// The most rows either section holds.
pub const MAX_ROWS: usize = 200;

/// Which way a pipe runs, as the code's tables tell them apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Orientation {
    Horizontal,
    Vertical,
}

impl Orientation {
    pub fn word(self) -> &'static str {
        match self {
            Orientation::Horizontal => "horizontal",
            Orientation::Vertical => "vertical",
        }
    }
}

/// A row of the fittings table: for a system of `domain` (a pipe system's classification: `waste`, `storm`…), where the
/// flow goes `from` one way `to` another (for a junction, from the branch into the run it joins; for an elbow, either way
/// round), the parts allowed, and the sharpest turn an allowed elbow may make.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DirectionRow {
    pub domain: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<Orientation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<Orientation>,
    pub allowed: Vec<Part>,
    /// The sharpest an elbow of this row may turn, degrees; none: any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_angle: Option<f64>,
}

/// The plumbing code's fittings for a change of direction.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FittingsByOrientation {
    /// Under this angle with the horizontal, degrees, a pipe is horizontal.
    pub horizontal_under: f64,
    pub rows: Vec<DirectionRow>,
}

impl crate::codes::Section for FittingsByOrientation {
    const DISCIPLINE: crate::codes::Discipline = crate::codes::Discipline::Plumbing;
    const KEY: &'static str = "fittings_by_orientation";
    fn check(&self) -> Result<(), String> {
        if !self.horizontal_under.is_finite() || self.horizontal_under <= 0.0 || self.horizontal_under >= 90.0 {
            return Err("fittings by orientation: `horizontal_under` is an angle over 0° and under 90°".into());
        }
        if self.rows.len() > MAX_ROWS {
            return Err(format!("fittings by orientation: {MAX_ROWS} rows at most"));
        }
        let classes = super::Carrier::Pipe.classifications();
        for (i, r) in self.rows.iter().enumerate() {
            if !classes.contains(&r.domain.as_str()) {
                return Err(format!(
                    "fittings by orientation, row {}: `domain` is one of {}, not `{}`",
                    i + 1,
                    classes.join(", "),
                    r.domain
                ));
            }
            if r.allowed.is_empty() || r.allowed.len() > Part::ALL.len() {
                return Err(format!("fittings by orientation, row {}: `allowed` names the parts allowed", i + 1));
            }
            if r.max_angle.is_some_and(|a| !a.is_finite() || a <= 0.0 || a > 180.0) {
                return Err(format!("fittings by orientation, row {}: `max_angle` is over 0° and up to 180°", i + 1));
            }
        }
        Ok(())
    }
}

/// What the table says of a part at a joint.
#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    /// No row speaks of it: anything goes.
    Free,
    Allowed,
    /// Refused, and what the code allows there instead, as a message ends.
    Refused(String),
}

impl FittingsByOrientation {
    /// The orientation of a pipe whose direction is `d` (a unit vector).
    pub fn orientation(&self, d: [f64; 3]) -> Orientation {
        let level = (d[0] * d[0] + d[1] * d[1]).sqrt();
        if d[2].abs().atan2(level).to_degrees() < self.horizontal_under { Orientation::Horizontal } else { Orientation::Vertical }
    }

    /// What the table says of `part` turning `angle` degrees (an elbow's), for a system of `domain`, from `from` to `to`
    /// (an elbow's either way round).
    pub fn verdict(&self, domain: &str, from: Orientation, to: Orientation, part: Part, angle: Option<f64>) -> Verdict {
        let fits = |r: &DirectionRow, f: Orientation, t: Orientation| {
            r.domain == domain && r.from.is_none_or(|x| x == f) && r.to.is_none_or(|x| x == t)
        };
        let either = part == Part::Elbow;
        let rows: Vec<&DirectionRow> = self.rows.iter().filter(|r| fits(r, from, to) || (either && fits(r, to, from))).collect();
        if rows.is_empty() {
            return Verdict::Free;
        }
        let ok = rows.iter().any(|r| r.allowed.contains(&part) && angle.is_none_or(|a| r.max_angle.is_none_or(|m| a <= m + 1e-6)));
        if ok {
            return Verdict::Allowed;
        }
        let mut parts: Vec<String> = Vec::new();
        for r in &rows {
            for p in &r.allowed {
                let w = match (p, r.max_angle) {
                    (Part::Elbow, Some(m)) => format!("an elbow of {m}° at most"),
                    _ => p.named(),
                };
                if !parts.contains(&w) {
                    parts.push(w);
                }
            }
        }
        Verdict::Refused(parts.join(" or "))
    }
}

/// A row of the least slopes: a drain of `domain` from `from_dn` (none: the smallest) up to `up_to_dn` (none: the largest)
/// falls at `min` (a fraction) at least.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SlopeRow {
    pub domain: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_dn: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub up_to_dn: Option<f64>,
    pub min: f64,
}

/// The plumbing code's least slopes of horizontal drains, by what they carry and their nominal size.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PipeSlopes {
    pub rows: Vec<SlopeRow>,
}

impl crate::codes::Section for PipeSlopes {
    const DISCIPLINE: crate::codes::Discipline = crate::codes::Discipline::Plumbing;
    const KEY: &'static str = "pipe_slopes";
    fn check(&self) -> Result<(), String> {
        if self.rows.len() > MAX_ROWS {
            return Err(format!("pipe slopes: {MAX_ROWS} rows at most"));
        }
        let classes = super::Carrier::Pipe.classifications();
        for (i, r) in self.rows.iter().enumerate() {
            if !classes.contains(&r.domain.as_str()) {
                return Err(format!("pipe slopes, row {}: `domain` is one of {}, not `{}`", i + 1, classes.join(", "), r.domain));
            }
            if !r.min.is_finite() || r.min <= 0.0 || r.min > 1.0 {
                return Err(format!("pipe slopes, row {}: `min` is a fraction over 0 and up to 1", i + 1));
            }
            let dn = |v: Option<f64>| v.is_none_or(|d| d.is_finite() && d > 0.0 && d <= 10_000.0);
            if !dn(r.from_dn) || !dn(r.up_to_dn) || matches!((r.from_dn, r.up_to_dn), (Some(a), Some(b)) if a > b) {
                return Err(format!(
                    "pipe slopes, row {}: `from_dn` and `up_to_dn` are nominal sizes, the first not over the second",
                    i + 1
                ));
            }
        }
        Ok(())
    }
}

impl PipeSlopes {
    /// The least slope (a fraction) of a horizontal drain of `domain` and nominal size `dn`, where a row gives one.
    pub fn least(&self, domain: &str, dn: f64) -> Option<f64> {
        self.rows
            .iter()
            .filter(|r| r.domain == domain && r.from_dn.is_none_or(|a| dn >= a - 1e-6) && r.up_to_dn.is_none_or(|b| dn <= b + 1e-6))
            .map(|r| r.min)
            .reduce(f64::max)
    }
}
