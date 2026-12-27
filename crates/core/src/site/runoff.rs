//! How much of the rain on a surface runs off it: the runoff coefficients of the Rational Method by kind of surface, and
//! the least slope a paved surface drains at. The numbers are a building code's (`data/codes/plumbing/hec-22.json`, the
//! Plumbing tab's Stormwater Runoff section); here is how a material is read as a kind of surface, and the method:
//! Q = C · i · A ([the site](../../../../docs/areas/site.md#stormwater)).

use serde::{Deserialize, Serialize};

use crate::language::Language;

/// A kind of surface as the table has it: the range of its coefficient, and for the kinds the table splits by slope,
/// the slopes this row is for (fractions; no `slope_to`, and steeper).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Surface {
    pub key: String,
    /// What materials are read as: several rows of one class differ by slope.
    pub class: String,
    pub low: f64,
    pub high: f64,
    /// Paved: held to the least slope a paved surface drains at.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub paved: bool,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub slope_from: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slope_to: Option<f64>,
}

fn is_zero(x: &f64) -> bool {
    *x == 0.0
}

/// A word that a material's name holds, in English or the project's language, and the class it is read as.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Word {
    pub word: String,
    pub class: String,
}

/// The Stormwater Runoff section.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunoffRules {
    pub surfaces: Vec<Surface>,
    pub materials: Vec<Word>,
    /// The class of ground whose material no word matches, and of an exterior floor's.
    pub ground: String,
    pub paving: String,
    /// The least slope a paved surface is given, as a fraction.
    pub paving_min_slope: f64,
}

impl crate::codes::Section for RunoffRules {
    const DISCIPLINE: crate::codes::Discipline = crate::codes::Discipline::Plumbing;
    const KEY: &'static str = "runoff";
    fn check(&self) -> Result<(), String> {
        if self.surfaces.is_empty() || self.surfaces.len() > 200 || self.materials.len() > 500 {
            return Err("runoff: some surfaces, 200 at most, and 500 material words at most".into());
        }
        for s in &self.surfaces {
            let named = |t: &str| !t.is_empty() && t.chars().count() <= 40;
            if !named(&s.key) || !named(&s.class) {
                return Err("runoff: each surface has a `key` and a `class` of 40 characters at most".into());
            }
            if !(s.low.is_finite() && s.high.is_finite() && 0.0 <= s.low && s.low <= s.high && s.high <= 1.0) {
                return Err(format!("runoff: surface `{}`: its coefficient runs from `low` to `high`, between 0 and 1", s.key));
            }
            let to = s.slope_to.unwrap_or(f64::INFINITY);
            if !(s.slope_from.is_finite() && s.slope_from >= 0.0 && to > s.slope_from) {
                return Err(format!("runoff: surface `{}`: its slopes run from `slope_from` up to `slope_to`, fractions", s.key));
            }
        }
        let mut keys: Vec<&str> = self.surfaces.iter().map(|s| s.key.as_str()).collect();
        keys.sort_unstable();
        if keys.windows(2).any(|w| w.first() == w.get(1)) {
            return Err("runoff: two surfaces have one `key`".into());
        }
        let class = |c: &str| self.surfaces.iter().any(|s| s.class == c);
        if let Some(w) = self.materials.iter().find(|w| w.word.trim().is_empty() || w.word.chars().count() > 60 || !class(&w.class)) {
            return Err(format!("runoff: material word `{}` names class `{}`: a word, and a class some surface has", w.word, w.class));
        }
        if !class(&self.ground) || !class(&self.paving) {
            return Err("runoff: `ground` and `paving` each name a class some surface has".into());
        }
        if !(self.paving_min_slope.is_finite() && (0.0..=1.0).contains(&self.paving_min_slope)) {
            return Err("runoff: `paving_min_slope` is a fraction from 0 to 1".into());
        }
        Ok(())
    }
}

/// Which of a range a coefficient is taken from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Low,
    Mid,
    High,
}

impl Pick {
    pub fn of(self, s: &Surface) -> f64 {
        match self {
            Pick::Low => s.low,
            Pick::Mid => (s.low + s.high) / 2.0,
            Pick::High => s.high,
        }
    }
}

impl RunoffRules {
    /// The class a material named `material` is read as: the first word its name holds, as written or in `language`;
    /// `fallback` (the rules' `ground` or `paving`) when none does.
    pub fn class<'a>(&'a self, language: Language, material: &str, fallback: &'a str) -> &'a str {
        let name = material.to_lowercase();
        self.materials
            .iter()
            .find(|w| {
                let word = w.word.to_lowercase();
                !word.is_empty() && (name.contains(&word) || name.contains(&language.word(&w.word).to_lowercase()))
            })
            .map_or(fallback, |w| w.class.as_str())
    }

    /// The row of `class` for ground that falls `slope` (a fraction): the one whose slopes hold it, else the class's
    /// steepest.
    pub fn surface(&self, class: &str, slope: f64) -> Option<&Surface> {
        let rows = || self.surfaces.iter().filter(|s| s.class == class);
        rows()
            .find(|s| slope >= s.slope_from && s.slope_to.is_none_or(|to| slope < to))
            .or_else(|| rows().max_by(|a, b| a.slope_from.total_cmp(&b.slope_from)))
    }
}

/// The Rational Method: the flow off `area_m2` of surface with coefficient `c` under rain of `rainfall` mm/h, L/min.
pub fn rational(c: f64, rainfall: f64, area_m2: f64) -> f64 {
    c * crate::storm::design_flow(rainfall, area_m2)
}
