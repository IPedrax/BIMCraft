//! Sprinklers: components of the Irrigation Sprinkler category whose family has a `Radius` and an `Arc`. What each throws, its
//! instance's; how far and how wide it may, how much water it gives and at what pressure, its type's, by the names below, so
//! Type Properties, a file and a schedule read them as any parameter. The starter types are the irrigation code's
//! (`plumbing.sprinkler_heads`), never numbers here.
//!
//! **Flow.** A type says what a full circle gives at its least and its greatest throw. Between them the flow goes as the square
//! of the throw, the area it waters, and in proportion to the arc, so heads of one type give water at one rate (matched
//! precipitation). An instance's `Nozzle Flow` over 0 is its own.

use std::f64::consts::{PI, TAU};

use serde::{Deserialize, Serialize};

use crate::family::{Category, Family};
use crate::geom::P2;
use crate::model::{Component, Element, Id, Model};

/// The instance parameters: how far it throws, mm (0, its type's greatest throw); the arc it waters, degrees; where the arc starts, degrees counter-clockwise
/// from the component's x, going on counter-clockwise; its flow, L/min (0, its type's); how high its nozzle stands, mm.
pub const RADIUS: &str = "Radius";
pub const ARC: &str = "Arc";
pub const START: &str = "Start Angle";
pub const NOZZLE_FLOW: &str = "Nozzle Flow";
pub const POPUP: &str = "Popup Height";
/// The type parameters: the ranges of the throw and the arc, a full circle's flow at each end of the throw, L/min, and the
/// pressure that takes, kPa.
pub const MIN_RADIUS: &str = "Minimum Radius";
pub const MAX_RADIUS: &str = "Maximum Radius";
pub const MIN_ARC: &str = "Minimum Arc";
pub const MAX_ARC: &str = "Maximum Arc";
pub const MIN_FLOW: &str = "Flow at Minimum Radius";
pub const MAX_FLOW: &str = "Flow at Maximum Radius";
pub const PRESSURE: &str = "Operating Pressure";

/// The most a head may give, L/min, and throw, mm: past any gun's.
pub const MAX_L_MIN: f64 = 10_000.0;
pub const MAX_THROW: f64 = 200_000.0;

/// One class of head of the irrigation code: a type of a starter family.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeadRow {
    pub family: String,
    pub name: String,
    pub kind: String,
    pub radius_mm: [f64; 2],
    pub arc_deg: [f64; 2],
    pub pressure_kpa: f64,
    /// What it gives set head to head (a head to each square of its throw), mm an hour; or `flow_l_min`, one flow at any throw.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub precip_mm_h: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flow_l_min: Option<f64>,
    /// How high its nozzle stands when it waters, mm, and its connector's nominal diameter.
    pub popup_mm: f64,
    pub dn: f64,
}

impl HeadRow {
    /// A full circle's flow at throw `radius`, L/min: 1 mm an hour over 1 m² is 1/60 L/min.
    pub fn full_flow(&self, radius: f64) -> f64 {
        self.flow_l_min.unwrap_or_else(|| self.precip_mm_h.unwrap_or(0.0) * (radius / 1000.0).powi(2) / 60.0)
    }
}

/// The irrigation code's heads (`plumbing.sprinkler_heads`): what the starter sprinkler families' types are made from.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Heads {
    pub rows: Vec<HeadRow>,
}

impl crate::codes::Section for Heads {
    const DISCIPLINE: crate::codes::Discipline = crate::codes::Discipline::Plumbing;
    const KEY: &'static str = "sprinkler_heads";
    fn check(&self) -> Result<(), String> {
        if self.rows.len() > 200 {
            return Err("heads: up to 200 rows".into());
        }
        for r in &self.rows {
            let who = format!("head `{}`", r.name);
            for (what, x) in [("family", &r.family), ("name", &r.name)] {
                if x.trim().is_empty() || x.len() > crate::model::MAX_TEXT {
                    return Err(format!("heads: each row has a `{what}`"));
                }
            }
            if !Category::IrrigationSprinkler.kinds().iter().any(|(k, _)| *k == r.kind) {
                return Err(format!("{who}: `{}` is no kind of sprinkler", r.kind));
            }
            range_check(&who, "radius_mm", r.radius_mm, MAX_THROW)?;
            range_check(&who, "arc_deg", r.arc_deg, 360.0)?;
            if r.precip_mm_h.is_some() == r.flow_l_min.is_some() {
                return Err(format!("{who}: `precip_mm_h` or `flow_l_min`, one of them"));
            }
            let flows = r.radius_mm.map(|x| r.full_flow(x));
            if flows.iter().any(|q| !q.is_finite() || *q <= 0.0 || *q > MAX_L_MIN) {
                return Err(format!("{who}: it gives over 0 and up to {MAX_L_MIN} L/min"));
            }
            for (what, x, most) in [("pressure_kpa", r.pressure_kpa, 5000.0), ("popup_mm", r.popup_mm, 5000.0), ("dn", r.dn, 1000.0)] {
                if !x.is_finite() || x <= 0.0 || x > most {
                    return Err(format!("{who}: `{what}` is over 0 and up to {most}"));
                }
            }
        }
        Ok(())
    }
}

fn range_check(who: &str, what: &str, [lo, hi]: [f64; 2], most: f64) -> Result<(), String> {
    if !lo.is_finite() || !hi.is_finite() || lo <= 0.0 || lo > hi || hi > most {
        return Err(format!("{who}: `{what}` goes from over 0 up to {most}, the least first, not {lo} to {hi}"));
    }
    Ok(())
}

/// A placed sprinkler, as its family, its type and itself say.
#[derive(Clone, Debug, PartialEq)]
pub struct Head {
    pub kind: String,
    /// Its throw, mm.
    pub radius: f64,
    /// The arc it waters and where that starts, degrees.
    pub arc: f64,
    pub start: f64,
    pub popup: f64,
    pub radius_range: Option<[f64; 2]>,
    pub arc_range: Option<[f64; 2]>,
    /// A full circle's flow at the ends of its throw, L/min.
    pub flows: Option<[f64; 2]>,
    pub pressure_kpa: Option<f64>,
    /// Its own flow, L/min, over its type's.
    pub nozzle: Option<f64>,
}

/// Whether components of family `f` are sprinklers: of the category, with a throw and an arc.
pub fn throws(f: &Family) -> bool {
    f.category == Category::IrrigationSprinkler && [RADIUS, ARC].iter().all(|n| f.parameters.iter().any(|p| p.name == *n))
}

impl Head {
    /// Component `c` of family `f` as a sprinkler; none for what is none, or whose values don't resolve.
    pub fn of(f: &Family, c: &Component) -> Option<Head> {
        if !throws(f) {
            return None;
        }
        let x = |name: &str| crate::plants::generic::number(f, c, name);
        let pair = |a: &str, b: &str| x(a).zip(x(b)).filter(|(p, q)| *p > 0.0 && *q > 0.0).map(|(p, q)| [p, q]);
        let radius_range = pair(MIN_RADIUS, MAX_RADIUS);
        let radius = x(RADIUS)?;
        Some(Head {
            kind: f.kind.clone().unwrap_or_default(),
            radius: if radius == 0.0 { radius_range.map_or(0.0, |r| r[1]) } else { radius }.clamp(0.0, MAX_THROW),
            arc: x(ARC)?.clamp(0.0, 360.0),
            start: x(START).unwrap_or(0.0),
            popup: x(POPUP).unwrap_or(0.0),
            radius_range,
            arc_range: pair(MIN_ARC, MAX_ARC),
            flows: pair(MIN_FLOW, MAX_FLOW),
            pressure_kpa: x(PRESSURE).filter(|p| *p > 0.0),
            nozzle: x(NOZZLE_FLOW).filter(|q| *q > 0.0),
        })
    }

    /// What it gives, L/min: its own flow, else its type's at its throw and arc; none where neither says.
    pub fn flow_l_min(&self) -> Option<f64> {
        if self.nozzle.is_some() {
            return self.nozzle;
        }
        let [q0, q1] = self.flows?;
        let full = match self.radius_range {
            Some([r0, r1]) if r1 - r0 > 1e-9 => {
                let t = (self.radius.powi(2) - r0.powi(2)) / (r1.powi(2) - r0.powi(2));
                q0 + (q1 - q0) * t.clamp(0.0, 1.0)
            }
            _ => q1,
        };
        Some(full * self.arc / 360.0)
    }

    /// What it gives the ground it answers for, mm an hour, set head to head: its arc's share of the square of its throw.
    pub fn precip_mm_h(&self) -> Option<f64> {
        let share = (self.radius / 1000.0).powi(2) * self.arc / 360.0;
        self.flow_l_min().filter(|_| share > 1e-9).map(|q| q * 60.0 / share)
    }

    /// The ground it reaches, m²: its sector.
    pub fn area_m2(&self) -> f64 {
        PI * (self.radius / 1000.0).powi(2) * self.arc / 360.0
    }

    pub fn full_circle(&self) -> bool {
        self.arc >= 360.0 - 1e-6
    }
}

/// Where a sprinkler throws, in plan: from `at`, `arc` radians counter-clockwise from heading `from`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sector {
    pub at: P2,
    pub radius: f64,
    pub from: f64,
    pub arc: f64,
}

impl Sector {
    /// Component `c`'s, turned and mirrored as it is.
    pub fn of(m: &Model, c: &Component) -> Option<Sector> {
        let head = Head::of(m.families.get(&c.family)?, c)?;
        let (start, arc) = (head.start.to_radians(), head.arc.to_radians());
        // Mirrored across its own x, the arc runs the other way from there: from its far edge, counter-clockwise again.
        let from = c.angle.to_radians() + if c.mirrored { -(start + arc) } else { start };
        (c.at.is_finite() && from.is_finite()).then_some(Sector { at: c.at, radius: head.radius, from: from.rem_euclid(TAU), arc })
    }

    pub fn full(&self) -> bool {
        self.arc >= TAU - 1e-9
    }

    /// Whether it wets `p`.
    pub fn covers(&self, p: P2) -> bool {
        let d = p - self.at;
        if d.length() > self.radius + 1e-6 {
            return false;
        }
        self.full() || d.length() <= 1e-6 || (d.1.atan2(d.0) - self.from + 1e-9).rem_euclid(TAU) <= self.arc + 2e-9
    }

    fn point(&self, a: f64) -> P2 {
        P2(self.at.0 + self.radius * a.cos(), self.at.1 + self.radius * a.sin())
    }

    /// Its edge: the arc alone for a full circle (closed), else out from the head, round the arc and back.
    pub fn outline(&self) -> Vec<P2> {
        let steps = ((self.arc / TAU * 96.0).ceil() as usize).clamp(4, 96);
        let mut out: Vec<P2> = (0..=steps).map(|k| self.point(self.from + self.arc * k as f64 / steps as f64)).collect();
        if !self.full() {
            out.insert(0, self.at);
            out.push(self.at);
        }
        out
    }

    /// The middle of its arc, as a heading.
    pub fn middle(&self) -> f64 {
        self.from + self.arc / 2.0
    }

    /// Lines at 45 degrees over the ground it wets, `step` mm apart on one lattice for every head, so heads that overlap draw
    /// one hatch and dry ground between them stays blank. At most `most` of them; the step grows to keep to it.
    pub fn hatch(&self, step: f64, most: usize) -> Vec<[P2; 2]> {
        if self.radius <= 0.0 || !step.is_finite() || step <= 0.0 {
            return Vec::new();
        }
        let mut step = step;
        while 2.0 * self.radius / step > most.max(1) as f64 {
            step *= 2.0;
        }
        let (u, n) = (P2(0.5f64.sqrt(), 0.5f64.sqrt()), P2(-(0.5f64.sqrt()), 0.5f64.sqrt()));
        let (along, off) = (self.at.dot(u), self.at.dot(n));
        let mut out = Vec::new();
        let (first, last) = (((off - self.radius) / step).ceil(), ((off + self.radius) / step).floor());
        for k in 0..=((last - first).max(0.0) as usize) {
            let v = (first + k as f64) * step;
            let half = (self.radius.powi(2) - (v - off).powi(2)).max(0.0).sqrt();
            let at = |s: f64| P2(u.0 * s + n.0 * v, u.1 * s + n.1 * v);
            // Where the line crosses the arc's two straight edges, and its ends on the circle: the stretches between are in or out.
            let mut cuts = vec![along - half, along + half];
            if !self.full() {
                for a in [self.from, self.from + self.arc] {
                    let (e, d) = (P2(a.cos(), a.sin()), v - off);
                    let across = e.dot(n);
                    if across.abs() > 1e-12 && (0.0..=self.radius).contains(&(d / across)) {
                        cuts.push(along + e.dot(u) * d / across);
                    }
                }
            }
            cuts.sort_by(f64::total_cmp);
            for w in cuts.windows(2) {
                if let [a, b] = *w
                    && b - a > 1e-6
                    && self.covers(at((a + b) / 2.0))
                {
                    out.push([at(a), at(b)]);
                }
            }
        }
        out
    }
}

/// The sprinklers of `m`, with where each throws.
pub fn all(m: &Model) -> Vec<(Id, Head, Sector)> {
    m.elements
        .iter()
        .filter_map(|(id, e)| {
            let Element::Component(c) = e else { return None };
            Some((*id, Head::of(m.families.get(&c.family)?, c)?, Sector::of(m, c)?))
        })
        .collect()
}

/// What the model's rules ask of a placed sprinkler `c` of family `f` (`who`, as an error names it): a throw and an arc its
/// type's nozzles reach, a flow no head is past.
pub fn check_component(who: &str, f: &Family, c: &Component) -> Result<(), String> {
    let Some(head) = Head::of(f, c) else { return Ok(()) };
    // As typed, not as clamped.
    let said = |name: &str| crate::plants::generic::number(f, c, name).unwrap_or(0.0);
    for (name, range, unit) in [(RADIUS, head.radius_range, "mm"), (ARC, head.arc_range, "degrees")] {
        let x = said(name);
        if name == RADIUS && x == 0.0 {
            continue;
        }
        let [lo, hi] = range.unwrap_or(if name == RADIUS { [0.0, MAX_THROW] } else { [0.0, 360.0] });
        if !(lo - 1e-6..=hi + 1e-6).contains(&x) || x <= 0.0 {
            return Err(format!("{who}: `{name}` is {lo} to {hi} {unit} for type `{}`, not {x}", c.type_name));
        }
    }
    for (name, most, unit) in [(NOZZLE_FLOW, MAX_L_MIN, "L/min"), (POPUP, 5000.0, "mm")] {
        let x = said(name);
        if !(0.0..=most).contains(&x) {
            return Err(format!("{who}: `{name}` is 0 to {most} {unit}, not {x}"));
        }
    }
    if said(START).abs() > 360.0 {
        return Err(format!("{who}: `{START}` is -360 to 360 degrees, not {}", said(START)));
    }
    Ok(())
}
