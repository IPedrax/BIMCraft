//! A run type's routing preference, as Revit keeps one on a pipe or duct type: the segments its runs take their sizes from,
//! each over a range of sizes, and the fittings it joins them with (families that keep the fitting contract,
//! [`super::contract`]), each group's rules tried in order, the first that fits winning.
//!
//! With one, a run of the type is any size its segments list (`Run::size`), and its section is that size's
//! ([`Model::run_section`]); without one, a type is one size, as before.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{Carrier, Segment};
use crate::model::{Element, Model, Run, RunType};

/// The most segments a preference takes sizes from, and the most rules a group of fittings holds.
pub const MAX_RANGES: usize = 32;
pub const MAX_RULES: usize = 200;

/// A segment a preference takes sizes from, between `min` and `max` (nominal sizes, mm; none: from its smallest, to its
/// largest).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SegmentRange {
    pub segment: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
}

impl SegmentRange {
    /// Whether nominal size `dn` is in its range.
    pub fn holds(&self, dn: f64) -> bool {
        self.min.is_none_or(|m| dn >= m - 1e-6) && self.max.is_none_or(|m| dn <= m + 1e-6)
    }

    /// The range as numbers: from `min` (or nothing) to `max` (or everything).
    fn bounds(&self) -> (f64, f64) {
        (self.min.unwrap_or(f64::NEG_INFINITY), self.max.unwrap_or(f64::INFINITY))
    }
}

/// A rule of a group of fittings: a family (and one of its types), over a range of sizes. Tried in order.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FittingRule {
    pub family: String,
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub type_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    /// When it applies, besides its sizes (none: always).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<When>,
}

/// When a fitting rule applies: to a system of one of `domain` (a system's classification: `waste`, `vent`…), and where
/// the flow goes `from` one way `to` another (a junction's branch into the run it joins; an elbow's runs either way
/// round), each as the plumbing code tells horizontal from vertical ([`super::dwv`]). Each left out holds for any: a
/// drain's preference picks a sanitary tee only where a branch drops into a stack.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct When {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub domain: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<super::dwv::Orientation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<super::dwv::Orientation>,
    /// Only where the fitting's take-off leaves each run it joins its least stub: else the next rule is tried (a
    /// rectangular duct's radius elbows before its square throat).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fits: bool,
}

impl When {
    /// Whether it holds at a joint of a system of `domain` (none: its runs belong to no system the codes define), whose
    /// flow goes `from` one way `to` another; `either`, either way round (an elbow's).
    pub fn holds(&self, domain: Option<&str>, from: super::dwv::Orientation, to: super::dwv::Orientation, either: bool) -> bool {
        let domain_ok = self.domain.is_empty() || domain.is_some_and(|d| self.domain.iter().any(|x| x == d));
        let way =
            |f: super::dwv::Orientation, t: super::dwv::Orientation| self.from.is_none_or(|x| x == f) && self.to.is_none_or(|x| x == t);
        domain_ok && (way(from, to) || (either && way(to, from)))
    }
}

/// What a branch meeting a run's side is joined with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Junction {
    #[default]
    Tee,
    Wye,
    Tap,
}

/// A run type's routing preference.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoutingPreference {
    pub carrier: Carrier,
    /// Where its runs take their sizes; none, the type is one size, its `width` by its `depth`, joined with these fittings.
    #[serde(default)]
    pub segments: Vec<SegmentRange>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub elbow: Vec<FittingRule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub junction: Vec<FittingRule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cross: Vec<FittingRule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub transition: Vec<FittingRule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub union: Vec<FittingRule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cap: Vec<FittingRule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tap: Vec<FittingRule>,
    #[serde(default)]
    pub preferred_junction: Junction,
    /// The angles its elbows come in, degrees; none, any.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub angles: Vec<f64>,
    /// A conduit's: its bends are drawn as part of the conduit, on the code's radius (`electrical.conduit_bends`), not as
    /// elbows (Revit's conduit bends).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bend_in_run: bool,
}

impl RoutingPreference {
    /// The names it holds of library entries: its fitting rules' families and types. Its segments are the building codes'.
    pub(crate) fn names_mut(&mut self, f: &mut crate::names::Sink) {
        let RoutingPreference {
            carrier: _,
            segments: _,
            elbow,
            junction,
            cross,
            transition,
            union,
            cap,
            tap,
            preferred_junction: _,
            angles: _,
            bend_in_run: _,
        } = self;
        for rule in [elbow, junction, cross, transition, union, cap, tap].into_iter().flatten() {
            let FittingRule { family, type_name, min: _, max: _, when: _ } = rule;
            let mut named = |k: &crate::library::Kind, n: &mut String| f(crate::names::Slot::on("fitting"), k, n);
            match type_name {
                Some(t) => crate::library::family_and_type(family, t, &mut named),
                None => named(&crate::library::Kind::Family, family),
            }
        }
    }

    /// The groups of fitting rules, by name.
    pub fn groups(&self) -> [(&'static str, &[FittingRule]); 7] {
        [
            ("elbow", &self.elbow),
            ("junction", &self.junction),
            ("cross", &self.cross),
            ("transition", &self.transition),
            ("union", &self.union),
            ("cap", &self.cap),
            ("tap", &self.tap),
        ]
    }

    /// The first of its segments, in `segments`, whose range holds nominal size `dn` and that lists it.
    pub fn segment_for<'a>(&self, segments: &'a BTreeMap<String, Segment>, dn: f64) -> Option<(&'a str, &'a Segment)> {
        self.segments.iter().filter(|r| r.holds(dn)).find_map(|r| {
            let (name, s) = segments.get_key_value(&r.segment)?;
            s.size(dn).map(|_| (name.as_str(), s))
        })
    }

    /// The sizes it may take, with `segments`, as an error says them.
    pub fn listed(&self, segments: &BTreeMap<String, Segment>) -> String {
        let mut out = Vec::new();
        for r in &self.segments {
            let Some(s) = segments.get(&r.segment) else { continue };
            if s.round() {
                let n: Vec<String> = s.sizes.iter().filter(|z| r.holds(z.dn)).map(|z| format!("{}", z.dn)).collect();
                out.push(format!("{} ({})", r.segment, n.join(", ")));
            } else {
                out.push(format!("{} ({})", r.segment, s.listed()));
            }
        }
        out.join("; ")
    }

    /// What can't be a preference of a type of `category`, with the segments in force (`segments`) and the model's families.
    pub fn check(&self, category: &str, segments: &BTreeMap<String, Segment>, m: &Model) -> Result<(), String> {
        if Carrier::of(category) != Some(self.carrier) {
            return Err(format!("a {category} type's routing preference is for {category}s, not {}s", self.carrier.category()));
        }
        if self.segments.len() > MAX_RANGES {
            return Err(format!("a routing preference takes sizes from up to {MAX_RANGES} segments"));
        }
        for r in &self.segments {
            let Some(s) = segments.get(&r.segment) else {
                let names: Vec<&str> = segments.keys().map(String::as_str).collect();
                return Err(format!(
                    "segment `{}` is none the codes define for {}s: they define {}",
                    r.segment,
                    self.carrier.category(),
                    if names.is_empty() { "none".to_string() } else { names.join(", ") }
                ));
            };
            let (lo, hi) = r.bounds();
            if lo.is_nan() || hi.is_nan() || lo > hi || [r.min, r.max].iter().flatten().any(|x| !x.is_finite()) {
                return Err(format!("segment `{}`'s range goes from a size up to a larger one", r.segment));
            }
            if !s.round() && (r.min.is_some() || r.max.is_some()) {
                return Err(format!("segment `{}` is rectangular: it takes no range of nominal sizes", r.segment));
            }
        }
        // Two round segments over one size would make it ambiguous which a run of that size is.
        let round: Vec<&SegmentRange> = self.segments.iter().filter(|r| segments.get(&r.segment).is_some_and(Segment::round)).collect();
        for (i, a) in round.iter().enumerate() {
            for b in round.iter().skip(i + 1) {
                let ((a0, a1), (b0, b1)) = (a.bounds(), b.bounds());
                if a0 <= b1 && b0 <= a1 {
                    return Err(format!("segments `{}` and `{}` overlap in size: give each its own range", a.segment, b.segment));
                }
            }
        }
        if self.segments.iter().filter(|r| segments.get(&r.segment).is_some_and(|s| !s.round())).count() > 1 {
            return Err("a routing preference takes a rectangular size from one segment".into());
        }
        if self.angles.len() > MAX_RULES || self.angles.iter().any(|a| !a.is_finite() || *a <= 0.0 || *a >= 180.0) {
            return Err("an elbow's angle is over 0° and under 180°".into());
        }
        for (group, rules) in self.groups() {
            if rules.len() > MAX_RULES {
                return Err(format!("the {group} group holds up to {MAX_RULES} rules"));
            }
            for rule in rules {
                let Some(f) = m.families.get(&rule.family) else {
                    return Err(format!("the {group} rule names family `{}`, which the project hasn't", rule.family));
                };
                // Only a family that keeps the fitting contract can be placed by the solver, and only in its part's group.
                let Some(role) = &f.routing else {
                    return Err(format!(
                        "the {group} rule names family `{}`, which has no fitting contract (`routing`): give it one, or name a \
                         built-in fitting",
                        rule.family
                    ));
                };
                if role.carrier != self.carrier {
                    return Err(format!(
                        "the {group} rule names family `{}`, a {} fitting: a {} type's fittings are {} fittings",
                        rule.family,
                        role.carrier.noun(),
                        self.carrier.noun(),
                        self.carrier.noun()
                    ));
                }
                if role.part.group() != group {
                    return Err(format!(
                        "the {group} rule names family `{}`, which is {}: the {group} group takes {}",
                        rule.family,
                        role.part.named(),
                        match group {
                            "junction" => "tees and wyes".to_string(),
                            "cross" => "crosses".to_string(),
                            g => format!("{g}s"),
                        }
                    ));
                }
                if let Some(t) = &rule.type_name
                    && !f.types.contains_key(t)
                {
                    return Err(format!("the {group} rule names type `{t}`, which family `{}` hasn't", rule.family));
                }
                if let Some(w) = &rule.when {
                    let classes = self.carrier.classifications();
                    if w.domain.len() > classes.len() {
                        return Err(format!("the {group} rule of `{}` names each domain once", rule.family));
                    }
                    if let Some(d) = w.domain.iter().find(|d| !classes.contains(&d.as_str())) {
                        return Err(format!(
                            "the {group} rule of `{}` applies to domain `{d}`, which a {} system isn't: one of {}",
                            rule.family,
                            self.carrier.noun(),
                            classes.join(", ")
                        ));
                    }
                }
                let lo = rule.min.unwrap_or(0.0);
                if [rule.min, rule.max].iter().flatten().any(|x| !x.is_finite() || *x < 0.0) || rule.max.is_some_and(|x| x < lo) {
                    return Err(format!("the {group} rule of `{}` goes from a size up to a larger one", rule.family));
                }
            }
        }
        Ok(())
    }
}

/// A run's size, where its type has a routing preference: a round one's nominal size, or a rectangular one's width and depth.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum Size {
    Round { dn: f64 },
    Rect { width: f64, depth: f64 },
}

impl Size {
    /// As a person reads it: `DN 32`, `300 × 100`.
    pub fn shown(&self) -> String {
        match self {
            Size::Round { dn } => format!("DN {dn}"),
            Size::Rect { width, depth } => format!("{width} × {depth}"),
        }
    }

    /// The size a command's `size` asks for: a number is a nominal size, `{width, depth}` a rectangular one.
    pub fn parse(v: &serde_json::Value) -> Result<Size, String> {
        let s = match v {
            serde_json::Value::Number(n) => Size::Round { dn: n.as_f64().unwrap_or(f64::NAN) },
            v => serde_json::from_value::<Size>(v.clone()).map_err(|_| "a size is a nominal size or {width, depth}".to_string())?,
        };
        let ok = |x: f64| x.is_finite() && x > 0.0 && x <= super::settings::MAX_SIZE;
        match s {
            Size::Round { dn } if ok(dn) => Ok(s),
            Size::Rect { width, depth } if ok(width) && ok(depth) => Ok(s),
            _ => Err(format!("a size is over 0 and up to {} mm", super::settings::MAX_SIZE)),
        }
    }
}

/// A run's section: what is drawn, scheduled and exported of it. `inner` is a routed round run's inside diameter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RunSection {
    pub width: f64,
    pub depth: f64,
    pub round: bool,
    pub dn: Option<f64>,
    pub inner: Option<f64>,
}

impl Model {
    /// The section of run `r` of type `t`: its size's in the segment its type's routing preference takes it from, else the
    /// type's own (a type without a preference, a run without a size, or a size no segment lists any more, which
    /// [`check_size`] keeps commands from making).
    pub fn run_section(&self, r: &Run, t: &RunType) -> RunSection {
        let own = RunSection { width: t.width, depth: if t.round { t.width } else { t.depth }, round: t.round, dn: None, inner: None };
        let sec = match (&t.routing, r.size) {
            (Some(p), Some(Size::Round { dn })) => {
                let segments = self.segments(p.carrier);
                match p.segment_for(&segments, dn).and_then(|(_, s)| s.size(dn)) {
                    Some(z) => RunSection { width: z.outer, depth: z.outer, round: true, dn: Some(dn), inner: Some(z.inner) },
                    None => own,
                }
            }
            (Some(_), Some(Size::Rect { width, depth })) => RunSection { width, depth, round: false, dn: None, inner: None },
            _ => own,
        };
        // On its side, its width stands where its depth was.
        if !sec.round && super::carriers::on_side(r.roll) { RunSection { width: sec.depth, depth: sec.width, ..sec } } else { sec }
    }

    /// The largest section a run of type `t` may have: how far a search for its neighbours reaches round it.
    pub fn run_type_reach(&self, t: &RunType) -> f64 {
        let own = t.segments.iter().chain([t]).map(|t| t.width.abs().max(t.depth.abs())).fold(0.0, f64::max);
        let Some(p) = &t.routing else { return own };
        let segments = self.segments(p.carrier);
        p.segments.iter().filter_map(|r| segments.get(&r.segment)).map(Segment::largest).fold(own, f64::max)
    }
}

/// Whether run `e`, of `category` and its type `t`, may be `size`: its type has a routing preference, and one of its
/// segments lists the size. The error names the sizes it may be.
pub fn check_size(m: &Model, category: &str, type_name: &str, t: &RunType, size: &Size) -> Result<(), String> {
    let Some(p) = t.routing.as_ref() else {
        return Err(format!("{category} type `{type_name}` has no routing preference: its {category}s are its own size"));
    };
    let Some(p) = Some(p).filter(|p| !p.segments.is_empty()) else {
        return Err(format!("{category} type `{type_name}` takes sizes from no segment: its {category}s are its own size"));
    };
    let segments = m.segments(p.carrier);
    let fits = match size {
        Size::Round { dn } => p.segment_for(&segments, *dn).is_some(),
        Size::Rect { width, depth } => {
            p.segments.iter().filter_map(|r| segments.get(&r.segment)).any(|s| !s.round() && s.makes(*width, *depth))
        }
    };
    if fits {
        Ok(())
    } else {
        Err(format!("{category} type `{type_name}` comes in no {}: it comes in {}", size.shown(), p.listed(&segments)))
    }
}

/// Whether `codes` keep every routed type and sized run whole: each type's preference names segments they define, and each
/// run's size is one its type's segments list. What a codes change must not break (the building codes' commands call it).
pub(crate) fn settings_fit(m: &Model, codes: &crate::codes::Codes) -> Result<(), String> {
    let mut probe = Model::new("");
    probe.codes = crate::shared::Shared::new(codes.clone());
    probe.families = m.families.clone();
    for (category, types) in m.types.runs.iter() {
        for (name, t) in types {
            if let Some(p) = &t.routing {
                let segments = probe.segments(p.carrier);
                p.check(category, &segments, &probe).map_err(|e| format!("{category} type `{name}`: {e}"))?;
            }
        }
    }
    for (id, e) in m.elements.iter() {
        let (Some(r), Some(t)) = (e.run(), m.run_type(e)) else { continue };
        if let Some(size) = &r.size {
            check_size(&probe, e.category(), &r.type_name, t, size).map_err(|err| format!("{} {id}: {err}", e.category()))?;
        }
    }
    Ok(())
}

/// The runs of `m` an element names as routed: any of the four carriers.
pub fn routed(e: &Element) -> Option<(Carrier, &Run)> {
    Some((Carrier::of(e.category())?, e.run()?))
}
