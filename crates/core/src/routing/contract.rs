//! The fitting contract (WP7): what a fitting family promises the solver, so the built-in fittings and the ones a user loads
//! later are placed alike. A family's `routing` ([`FittingRole`]) says which carrier's fitting it is, which part (an elbow, a
//! tee …), the parameter its bend's or branch's angle is set by, and, for each connector, the parameters its run's size is
//! set into. [`Family::check`] holds the family to it by working the family out at two sizes and two angles.
//!
//! **The connector convention.** The family's origin is the joint's point, where its runs' lines meet; each connector stands
//! on the line out of it the way it faces, its distance along that line the fitting's take-off for that run.
//! - Connector 1 is the inlet, facing −x.
//! - An elbow's connector 2 turns from +x toward +y by its angle (a cable tray's vertical bend toward +z, inside, or −z,
//!   outside).
//! - A tee's connector 2 faces +x and its 3 +y; a wye's 2 faces +x and its 3 turns from +x toward +y by its angle.
//! - A cross's face −x, +x, +y and −y. A transition's and a union's face −x and +x. A cap has the one.
//! - A tap has one, its branch facing +y, its origin on the surface of the run it is cut into.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::Carrier;
use crate::family::{ConnectorShape, Family, Kind, Val};

/// What part of a run's joints a fitting is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Part {
    Elbow,
    Tee,
    Wye,
    Cross,
    Transition,
    Union,
    Cap,
    Tap,
}

impl Part {
    pub const ALL: [Part; 8] = [Part::Elbow, Part::Tee, Part::Wye, Part::Cross, Part::Transition, Part::Union, Part::Cap, Part::Tap];

    /// Its name, as a contract and a message give it.
    pub fn word(self) -> &'static str {
        match self {
            Part::Elbow => "elbow",
            Part::Tee => "tee",
            Part::Wye => "wye",
            Part::Cross => "cross",
            Part::Transition => "transition",
            Part::Union => "union",
            Part::Cap => "cap",
            Part::Tap => "tap",
        }
    }

    /// Its name with its article: "an elbow", "a tee".
    pub fn named(self) -> String {
        let a = if matches!(self, Part::Elbow | Part::Union) { "an" } else { "a" };
        format!("{a} {}", self.word())
    }

    /// How many connectors it has.
    pub fn connectors(self) -> usize {
        match self {
            Part::Elbow | Part::Transition | Part::Union => 2,
            Part::Tee | Part::Wye => 3,
            Part::Cross => 4,
            Part::Cap | Part::Tap => 1,
        }
    }

    /// The family kind (`Family::kind`) a fitting of it is, which IFC writes its predefined type from.
    pub fn kind(self) -> &'static str {
        match self {
            Part::Elbow => "bend",
            Part::Union => "coupling",
            other => other.word(),
        }
    }

    /// Whether the solver sets its angle: an elbow's bend, a wye's branch.
    pub fn angled(self) -> bool {
        matches!(self, Part::Elbow | Part::Wye)
    }

    /// The group of a routing preference's rules that holds it (`junction` for a tee and a wye).
    pub fn group(self) -> &'static str {
        match self {
            Part::Tee | Part::Wye => "junction",
            other => other.word(),
        }
    }
}

/// Which way a cable tray's elbow bends: level, up (its inside on top) or down.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrayOrientation {
    Horizontal,
    VerticalInside,
    VerticalOutside,
}

/// A fitting family's contract.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FittingRole {
    pub carrier: Carrier,
    pub part: Part,
    /// A cable tray's elbow's: which way it bends; none, level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orientation: Option<TrayOrientation>,
    /// The parameter the solver sets to an elbow's bend or a wye's branch angle, degrees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle: Option<String>,
    /// The angles it can be set to, degrees, the least first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle_range: Option<[f64; 2]>,
    /// For each connector, in order, the parameters the solver sets to its run's size: a round one's `[diameter]`, a
    /// rectangular or an oval one's `[width, depth]`.
    pub sizes: Vec<Vec<String>>,
    /// A tap's: the parameters the solver sets to the size of the run it is cut into, `[diameter]` or `[width, depth]`, so
    /// its base can follow the run's surface.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub host: Vec<String>,
    /// An elbow's: the parameter the solver sets to the bend radius the code gives for its run's size (a conduit's,
    /// `electrical.conduit_bends`); none, the family's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<String>,
    /// A duct transition's: the parameter the solver sets to the steepest its sides may slope from the duct's axis, degrees
    /// (`mechanical.duct_fittings`); none, the family's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side_angle: Option<String>,
}

/// How far a connector may face from where the convention puts it, degrees, and stand off its line, mm.
pub const ANGLE_TOLERANCE: f64 = 0.5;
pub const PLACE_TOLERANCE: f64 = 0.5;

/// The sizes the check sets its size parameters to, mm, in each of its two passes: the k-th diameter, width or depth
/// parameter named takes the k-th of its row (round the row when there are more).
const DIAMETERS: [[f64; 4]; 2] = [[100.0, 80.0, 65.0, 50.0], [150.0, 125.0, 110.0, 90.0]];
const WIDTHS: [[f64; 4]; 2] = [[400.0, 300.0, 250.0, 200.0], [500.0, 450.0, 350.0, 300.0]];
const DEPTHS: [[f64; 4]; 2] = [[200.0, 150.0, 120.0, 100.0], [250.0, 220.0, 180.0, 160.0]];

/// The ways `part`'s connectors face at angle `theta` (degrees), as the convention puts them, unit vectors in the family's
/// axes.
pub fn directions(part: Part, orientation: Option<TrayOrientation>, theta: f64) -> Vec<[f64; 3]> {
    let (s, c) = theta.to_radians().sin_cos();
    let (x, nx, y, ny) = ([1.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, -1.0, 0.0]);
    let turned = match orientation {
        Some(TrayOrientation::VerticalInside) => [c, 0.0, s],
        Some(TrayOrientation::VerticalOutside) => [c, 0.0, -s],
        _ => [c, s, 0.0],
    };
    match part {
        Part::Elbow => vec![nx, turned],
        Part::Tee => vec![nx, x, y],
        Part::Wye => vec![nx, x, [c, s, 0.0]],
        Part::Cross => vec![nx, x, y, ny],
        Part::Transition | Part::Union => vec![nx, x],
        Part::Cap => vec![nx],
        Part::Tap => vec![y],
    }
}

/// A way a connector faces, as a message names it: `+x`, `−y` …, or its three numbers.
fn way(d: [f64; 3]) -> String {
    for (i, axis) in ["x", "y", "z"].iter().enumerate() {
        for sign in [1.0, -1.0] {
            let mut u = [0.0; 3];
            u[i] = sign;
            if degrees_between(d, u) < ANGLE_TOLERANCE {
                return format!("{}{axis}", if sign > 0.0 { "+" } else { "-" });
            }
        }
    }
    format!("({:.2}, {:.2}, {:.2})", d[0], d[1], d[2])
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn degrees_between(a: [f64; 3], b: [f64; 3]) -> f64 {
    let (la, lb) = (dot(a, a).sqrt(), dot(b, b).sqrt());
    if la < 1e-12 || lb < 1e-12 {
        return 180.0;
    }
    (dot(a, b) / (la * lb)).clamp(-1.0, 1.0).acos().to_degrees()
}

/// A size parameter's role: what the check sets it to.
#[derive(Clone, Copy, PartialEq)]
enum Role {
    Diameter,
    Width,
    Depth,
}

impl Family {
    /// What breaks its fitting contract, if it has one: the part's connectors, each of its carrier, sized by its own
    /// parameters and facing where the convention puts it, at two sizes and two angles.
    pub(crate) fn check_routing(&self) -> Result<(), String> {
        let Some(r) = &self.routing else { return Ok(()) };
        let part = r.part.named();
        if self.category.fitting_of() != Some(r.carrier) {
            return Err(format!(
                "a {} fitting's contract belongs to a family of the {} fittings, not of {}: change its category or its carrier",
                r.carrier.noun(),
                r.carrier.noun(),
                serde_json::to_value(self.category).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default()
            ));
        }
        if let Some(k) = &self.kind
            && k != r.part.kind()
        {
            return Err(format!("its kind is `{k}` but its contract makes it {part}: make its kind `{}`", r.part.kind()));
        }
        if r.orientation.is_some() && !(r.carrier == Carrier::CableTray && r.part == Part::Elbow) {
            return Err("only a cable tray's elbow has an orientation".into());
        }
        let want = r.part.connectors();
        if self.connectors.len() != want {
            return Err(format!(
                "{part} has {want} connector{}; this family has {}",
                if want == 1 { "" } else { "s" },
                self.connectors.len()
            ));
        }
        for (i, c) in self.connectors.iter().enumerate() {
            if c.kind.carrier() != Some(r.carrier) {
                return Err(format!(
                    "connector {} of {part} is a {} connector: a {} fitting's are {} connectors",
                    i + 1,
                    c.kind.word(),
                    r.carrier.noun(),
                    r.carrier.noun()
                ));
            }
        }
        if r.sizes.len() != want {
            return Err(format!(
                "its contract's `sizes` names the size parameters of each of its {want} connectors; it names {}",
                r.sizes.len()
            ));
        }
        // Each size parameter's role, the first it is named in deciding.
        let mut roles: Vec<(String, Role)> = Vec::new();
        for (i, (names, c)) in r.sizes.iter().zip(&self.connectors).enumerate() {
            let round = c.shape.unwrap_or_default() == ConnectorShape::Round;
            let parts: &[Role] = if round { &[Role::Diameter] } else { &[Role::Width, Role::Depth] };
            if names.len() != parts.len() {
                return Err(format!(
                    "connector {} is {}: its contract's sizes name {}",
                    i + 1,
                    if round { "round" } else { "rectangular or oval" },
                    if round { "its diameter's parameter" } else { "its width's and its depth's parameters" }
                ));
            }
            for (name, role) in names.iter().zip(parts) {
                self.settable(name, &[Kind::Length])?;
                if !roles.iter().any(|(n, _)| n == name) {
                    roles.push((name.clone(), *role));
                }
            }
        }
        if !r.host.is_empty() {
            if r.part != Part::Tap || !matches!(r.host.len(), 1 | 2) {
                return Err("only a tap names its host's size (`host`): a round run's diameter, or a width and a depth".into());
            }
            for name in &r.host {
                self.settable(name, &[Kind::Length])?;
            }
        }
        if let Some(name) = &r.radius {
            if r.part != Part::Elbow {
                return Err("only an elbow names a `radius` its code sets".into());
            }
            self.settable(name, &[Kind::Length])?;
        }
        if let Some(name) = &r.side_angle {
            if r.part != Part::Transition {
                return Err("only a transition names a `side_angle` its code sets".into());
            }
            self.settable(name, &[Kind::Angle, Kind::Number])?;
        }
        let range = match (r.part.angled(), &r.angle, r.angle_range) {
            (true, Some(a), Some([lo, hi])) => {
                self.settable(a, &[Kind::Angle, Kind::Number])?;
                if !(lo.is_finite() && hi.is_finite() && lo > 0.0 && lo <= hi && hi < 180.0) {
                    return Err(format!("{part}'s angle_range goes from an angle over 0° up to one under 180°: [{lo}, {hi}]"));
                }
                Some((a.as_str(), lo, hi))
            }
            (true, _, _) => return Err(format!("{part}'s contract names its `angle` parameter and its `angle_range`")),
            (false, None, None) => None,
            (false, _, _) => return Err(format!("{part} has no angle: leave its contract's `angle` and `angle_range` out")),
        };
        let Some(type_name) = self.types.keys().next() else {
            return Err(format!("{part} needs a type to be worked out at"));
        };
        for pass in 0..2 {
            let mut seeds = BTreeMap::new();
            let mut counts = [0usize; 3];
            let mut said = Vec::new();
            for (name, role) in &roles {
                let (row, k) = match role {
                    Role::Diameter => (&DIAMETERS, 0),
                    Role::Width => (&WIDTHS, 1),
                    Role::Depth => (&DEPTHS, 2),
                };
                let v = row[pass][counts[k] % 4];
                counts[k] += 1;
                seeds.insert(name.clone(), Val::Number(v));
                said.push(format!("`{name}` {v}"));
            }
            let theta = match range {
                Some((a, lo, hi)) => {
                    let t = lo + (hi - lo) * if pass == 0 { 0.25 } else { 0.75 };
                    seeds.insert(a.to_string(), Val::Number(t));
                    said.push(format!("`{a}` {t}°"));
                    t
                }
                None => 90.0,
            };
            let at = said.join(", ");
            let values = self
                .connector_values_seeded(type_name, &BTreeMap::new(), &seeds)
                .map_err(|e| format!("{part} worked out at {at} doesn't work out: {e}"))?;
            let ways = directions(r.part, r.orientation, theta);
            for (i, ((c, want), names)) in values.iter().zip(&ways).zip(&r.sizes).enumerate() {
                let who = format!("connector {} of {part}", i + 1);
                let Some(d) = c.direction else {
                    return Err(format!("{who} has no direction: it faces {}", way(*want)));
                };
                if degrees_between(d, *want) > ANGLE_TOLERANCE {
                    let turning = range.is_some() && i + 1 == want_turning(r.part);
                    return Err(match range {
                        Some((a, _, _)) if turning => format!(
                            "{who} should turn by `{a}` from +x toward {}; at {theta}° it turns {:.0}°: make its direction depend on `{a}`",
                            toward(r.orientation),
                            degrees_between(d, [1.0, 0.0, 0.0])
                        ),
                        _ => format!("{who} should face {}; it faces {}", way(*want), way(d)),
                    });
                }
                let Some(p) = c.at else {
                    return Err(format!("{who} has no place: it stands on the line out of the family's origin it faces along"));
                };
                let along = dot(p, *want);
                let off = [p[0] - want[0] * along, p[1] - want[1] * along, p[2] - want[2] * along];
                let off = dot(off, off).sqrt();
                if along < -PLACE_TOLERANCE || off > PLACE_TOLERANCE {
                    return Err(format!(
                        "{who} should stand on the line out of the family's origin (the joint's point) the way it faces; \
                         at {at} it is {off:.1} mm off it"
                    ));
                }
                let got: Vec<Option<f64>> = if names.len() == 1 { vec![c.size] } else { vec![c.width, c.depth] };
                for (name, x) in names.iter().zip(got) {
                    let Some(Val::Number(v)) = seeds.get(name) else { continue };
                    if x.is_none_or(|x| (x - v).abs() > 1e-6) {
                        return Err(format!(
                            "{who}'s size should be `{name}`: at {at} it comes to {}, not {v} mm; make it `{name}`",
                            x.map_or("nothing".to_string(), |x| format!("{x} mm"))
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    /// What can't be set by the solver about parameter `name`: it is one of the family's, of one of `kinds`, on each
    /// instance, worked out by no formula and reading no dimension.
    fn settable(&self, name: &str, kinds: &[Kind]) -> Result<(), String> {
        let Some(p) = self.parameters.iter().find(|p| p.name == name) else {
            return Err(format!("its contract names `{name}`, which is none of its parameters"));
        };
        if !kinds.contains(&p.kind) {
            return Err(format!(
                "its contract sets `{name}`, which isn't a {}",
                if kinds.contains(&Kind::Length) { "length" } else { "angle" }
            ));
        }
        if !p.instance {
            return Err(format!("`{name}` is a type parameter: the solver sets it on each fitting, so make it an instance parameter"));
        }
        if p.formula.is_some() || p.reporting {
            return Err(format!("`{name}` is worked out by a formula or a dimension: the solver sets it, so it takes none"));
        }
        Ok(())
    }
}

/// Which connector (1-based) turns by the angle: an elbow's 2nd, a wye's 3rd.
fn want_turning(part: Part) -> usize {
    if part == Part::Wye { 3 } else { 2 }
}

fn toward(orientation: Option<TrayOrientation>) -> &'static str {
    match orientation {
        Some(TrayOrientation::VerticalInside) => "+z",
        Some(TrayOrientation::VerticalOutside) => "-z",
        _ => "+y",
    }
}
