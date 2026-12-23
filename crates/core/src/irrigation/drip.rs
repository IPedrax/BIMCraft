//! Drip lines: irrigation pipes whose every metre gives water, at the rate their type sets (`RunType::drip`) or their own
//! (`Run::drip`). The rates of the starter drip lines are the irrigation code's (`plumbing.drip_lines`), never numbers in
//! the code here ([irrigation](../../../../docs/areas/irrigation.md#drip-lines)).

use serde::{Deserialize, Serialize};

use crate::model::{Element, Id, Model};

/// The most a drip line gives, L/h per metre: a cap, far over any line made (a few L/h a metre).
pub const MAX_RATE: f64 = 100.0;

/// A drip line type's emitters: what a metre of it gives, L/h, and, as information, how far apart its emitters stand
/// (mm) and the pressure they are rated at (kPa).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Drip {
    pub flow_l_h_per_m: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spacing_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pressure_kpa: Option<f64>,
}

impl Drip {
    /// What's wrong with it, said of `who`.
    pub fn check(&self, who: &str) -> Result<(), String> {
        check_rate(who, self.flow_l_h_per_m)?;
        if let Some(s) = self.spacing_mm
            && (!s.is_finite() || !(10.0..=5000.0).contains(&s))
        {
            return Err(format!("{who}: a drip line's emitters stand 10 to 5000 mm apart, not {s}"));
        }
        if let Some(p) = self.pressure_kpa
            && (!p.is_finite() || p <= 0.0 || p > 1000.0)
        {
            return Err(format!("{who}: a drip line's pressure is over 0 and up to 1000 kPa, not {p}"));
        }
        Ok(())
    }
}

/// Whether `rate` (L/h per metre) is one a drip line can give, said of `who`.
pub fn check_rate(who: &str, rate: f64) -> Result<(), String> {
    if !rate.is_finite() || rate <= 0.0 || rate > MAX_RATE {
        return Err(format!("{who}: a drip line gives over 0 and up to {MAX_RATE} L/h a metre, not {rate}"));
    }
    Ok(())
}

/// A drip line the irrigation code lists: its name, the pipe size it is (`dn`, of the segment `segment`), its emitters'
/// flow (L/h) and spacing (mm), and their pressure (kPa).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DripLine {
    pub name: String,
    pub segment: String,
    pub dn: f64,
    pub emitter_l_h: f64,
    pub spacing_mm: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pressure_kpa: Option<f64>,
}

impl DripLine {
    /// What a metre of it gives, L/h: its emitters' flow over their spacing.
    pub fn rate(&self) -> f64 {
        self.emitter_l_h * 1000.0 / self.spacing_mm
    }

    /// As a drip line type's emitters.
    pub fn drip(&self) -> Drip {
        Drip { flow_l_h_per_m: (self.rate() * 1000.0).round() / 1000.0, spacing_mm: Some(self.spacing_mm), pressure_kpa: self.pressure_kpa }
    }
}

/// The irrigation code's drip lines (`plumbing.drip_lines`): what new projects' drip line types are made from.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DripLines {
    pub rows: Vec<DripLine>,
}

impl crate::codes::Section for DripLines {
    const DISCIPLINE: crate::codes::Discipline = crate::codes::Discipline::Plumbing;
    const KEY: &'static str = "drip_lines";
    fn check(&self) -> Result<(), String> {
        if self.rows.len() > 100 {
            return Err("drip lines: up to 100 rows".into());
        }
        for r in &self.rows {
            let who = format!("drip line `{}`", r.name);
            if r.name.trim().is_empty() || r.name.len() > crate::model::MAX_TEXT {
                return Err("drip lines: each row has a name".into());
            }
            if !r.dn.is_finite() || r.dn <= 0.0 || r.dn > 1000.0 {
                return Err(format!("{who}: `dn` is a size over 0 and up to 1000 mm"));
            }
            if !r.emitter_l_h.is_finite() || r.emitter_l_h <= 0.0 || r.emitter_l_h > 1000.0 {
                return Err(format!("{who}: `emitter_l_h` is over 0 and up to 1000 L/h"));
            }
            if !r.spacing_mm.is_finite() || !(10.0..=5000.0).contains(&r.spacing_mm) {
                return Err(format!("{who}: `spacing_mm` is 10 to 5000 mm"));
            }
            r.drip().check(&who)?;
        }
        Ok(())
    }
}

/// What a metre of irrigation pipe `id` gives, L/h: its own rate, else its type's; none for a run that is no drip line.
pub fn rate(m: &Model, id: Id) -> Option<f64> {
    let e = m.elements.get(id)?;
    let Element::IrrigationPipe(r) = e else { return None };
    let t = m.run_type(e)?;
    let of_type = t.drip.as_ref().map(|d| d.flow_l_h_per_m)?;
    Some(r.drip.unwrap_or(of_type))
}

/// What drip line `id` gives, L/min: its length between its fittings (its cut length, along the ground where it follows
/// it), in metres, times its rate, over 60.
pub fn flow_l_min(m: &Model, id: Id) -> Option<f64> {
    let rate = rate(m, id)?;
    let len = crate::routing::fitting::cut_length(m, id)?;
    Some(len / 1000.0 * rate / 60.0)
}
