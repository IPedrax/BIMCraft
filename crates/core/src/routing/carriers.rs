//! The duct, cable tray and conduit layers' rules from the codes (R-9): the order a rectangular duct's elbows are tried in
//! and how steeply a duct's transition may change its section (`mechanical.duct_fittings`), the radii cable tray bends come
//! in (`electrical.cable_tray_bends`), and a conduit's least bend radius by its size (`electrical.conduit_bends`). Each is a
//! section of its discipline's code, the numbers data with their sources; this module holds how they are read, a duct's
//! roll about its axis, and where a conduit lands on a cable tray.
//!
//! The area: `docs/areas/routing.md` ("Ducts, trays and conduits").

use serde::{Deserialize, Serialize};

use crate::geom::P2;
use crate::model::{Element, Id, Model, TOL};
use crate::view3d::{P3, sub};

/// The most rows or values one of these sections holds.
pub const MAX_ROWS: usize = 100;
/// The largest radius or diameter a row may give, mm.
const MAX_MM: f64 = 10_000.0;

fn mm(x: f64) -> bool {
    x.is_finite() && x > 0.0 && x <= MAX_MM
}

/// The mechanical code's duct fittings: the centre-line radius ratios (R over the duct's width) a rectangular duct's radius
/// elbow is tried at, in order, before a square-throat elbow with turning vanes; and the steepest a transition's side may
/// slope from the duct's axis, degrees.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DuctFittings {
    pub elbow_ratios: Vec<f64>,
    pub transition_angle: f64,
}

impl crate::codes::Section for DuctFittings {
    const DISCIPLINE: crate::codes::Discipline = crate::codes::Discipline::Mechanical;
    const KEY: &'static str = "duct_fittings";
    fn check(&self) -> Result<(), String> {
        if self.elbow_ratios.len() > MAX_ROWS || self.elbow_ratios.iter().any(|r| !r.is_finite() || *r < 0.5 || *r > 10.0) {
            return Err(format!("duct fittings: `elbow_ratios` are up to {MAX_ROWS} radii over the width, each 0.5 to 10"));
        }
        if !self.transition_angle.is_finite() || self.transition_angle <= 0.0 || self.transition_angle >= 90.0 {
            return Err("duct fittings: `transition_angle` is an angle over 0° and under 90°".into());
        }
        Ok(())
    }
}

/// The electrical code's cable tray bends: the radii, mm, the bends come in, the least first.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CableTrayBends {
    pub radii: Vec<f64>,
}

impl crate::codes::Section for CableTrayBends {
    const DISCIPLINE: crate::codes::Discipline = crate::codes::Discipline::Electrical;
    const KEY: &'static str = "cable_tray_bends";
    fn check(&self) -> Result<(), String> {
        if self.radii.is_empty() || self.radii.len() > MAX_ROWS || !self.radii.iter().all(|r| mm(*r)) {
            return Err(format!("cable tray bends: `radii` are 1 to {MAX_ROWS} radii, mm, over 0 and up to {MAX_MM}"));
        }
        if self.radii.windows(2).any(|w| w[1] <= w[0]) {
            return Err("cable tray bends: `radii` go from the least to the largest, each once".into());
        }
        Ok(())
    }
}

/// A row of the conduit bends: a conduit of up to `outer` mm outside (the trade size `label` names) bends on a radius of
/// `radius` mm at the least.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConduitBend {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    pub outer: f64,
    pub radius: f64,
}

/// The electrical code's least radius of a conduit's bends, by its outside diameter.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConduitBends {
    pub rows: Vec<ConduitBend>,
}

impl crate::codes::Section for ConduitBends {
    const DISCIPLINE: crate::codes::Discipline = crate::codes::Discipline::Electrical;
    const KEY: &'static str = "conduit_bends";
    fn check(&self) -> Result<(), String> {
        if self.rows.len() > MAX_ROWS {
            return Err(format!("conduit bends: {MAX_ROWS} rows at most"));
        }
        for (i, r) in self.rows.iter().enumerate() {
            if !mm(r.outer) || !mm(r.radius) || r.label.chars().count() > 64 {
                return Err(format!("conduit bends, row {}: `outer` and `radius` are mm, over 0 and up to {MAX_MM}", i + 1));
            }
        }
        if self.rows.windows(2).any(|w| w[1].outer <= w[0].outer) {
            return Err("conduit bends: the rows go from the smallest conduit to the largest, each once".into());
        }
        Ok(())
    }
}

impl ConduitBends {
    /// The least bend radius of a conduit `outer` mm outside: the first row as big; none past the largest.
    pub fn radius(&self, outer: f64) -> Option<f64> {
        self.rows.iter().find(|r| r.outer + 0.5 >= outer).map(|r| r.radius)
    }
}

/// The name of a radius elbow's type of centre-line ratio `r`: `1.5 W`, `1.0 W`.
pub fn ratio_name(r: f64) -> String {
    let t = format!("{}", (r * 100.0).round() / 100.0);
    if t.contains('.') { format!("{t} W") } else { format!("{t}.0 W") }
}

/// A run's roll, degrees about its axis, taken into [0, 360).
pub fn roll_of(roll: f64) -> f64 {
    if roll.is_finite() { roll.rem_euclid(360.0) } else { 0.0 }
}

/// Whether a rectangular run rolled `roll` degrees lies on its side: its width standing where its depth was.
pub fn on_side(roll: f64) -> bool {
    let r = roll_of(roll);
    (r - 90.0).abs() < 1e-6 || (r - 270.0).abs() < 1e-6
}

/// The roll of each run of `category` along `path` (its points in the model): none (0) for one that runs along; for one
/// that stands upright, the quarter turn that lays its width across the way the run it carries on goes, a tray's open side
/// as its bend turns it. That run is the one before it or after it in `path`, else one of the model's that ends where it does.
pub(crate) fn riser_rolls(m: &Model, category: &str, path: &[P3]) -> Vec<f64> {
    let plan = |a: P3, b: P3| P2(b[0] - a[0], b[1] - a[1]);
    let along = |a: P3, b: P3| plan(a, b).dist(P2(0.0, 0.0)) > TOL;
    let ways: Vec<Option<P2>> =
        path.windows(2).map(|w| if let [a, b] = w { along(*a, *b).then(|| plan(*a, *b).unit()) } else { None }).collect();
    path.windows(2)
        .enumerate()
        .map(|(k, w)| {
            let [a, b] = w else { return 0.0 };
            if ways.get(k).copied().flatten().is_some() {
                return 0.0;
            }
            let way = ways[..k].iter().rev().flatten().next().or_else(|| ways[k..].iter().flatten().next()).copied().or_else(|| {
                // Drawn from a run's end: the way that run goes there, on through the riser's foot or its head.
                m.elements.values().filter(|e| e.category() == category).find_map(|e| {
                    let g = m.run_geom(e).filter(|g| !g.vertical())?;
                    let near = |p: P3, q: P3| super::fitting::dist(p, q) <= 1.0;
                    let u = plan(g.a, g.b).unit();
                    match (near(g.b, *a) || near(g.a, *b), near(g.a, *a) || near(g.b, *b)) {
                        (true, _) => Some(u),
                        (_, true) => Some(u * -1.0),
                        _ => None,
                    }
                })
            });
            let Some(way) = way else { return 0.0 };
            // A tray that turns up opens back the way it came, one that turns down opens on; unturned, it opens north.
            let open = if b[2] > a[2] { way * -1.0 } else { way };
            let angle = open.1.atan2(open.0).to_degrees() - 90.0;
            roll_of((angle / 90.0).round() * 90.0)
        })
        .collect()
}

/// What can't be a run's roll: a quarter turn, or a number of them.
pub fn check_roll(roll: f64) -> Result<(), String> {
    let r = roll_of(roll);
    let quarter = (r / 90.0).round() * 90.0;
    if !roll.is_finite() || roll.abs() > 360.0 || (r - quarter).abs() > 1e-6 {
        return Err(format!("a run's `roll` turns it on its side in quarter turns (0, 90, 180 or 270°), not {roll}"));
    }
    Ok(())
}

/// The cable tray whose top a conduit's end at `at` lands on: the tray's centre line within its half width of the point in
/// plan, between its ends, and its top within the model's tolerance (or a conduit's half diameter, `reach`) of the point.
/// The trays are found through the walls index's runs near the point, never by a scan.
pub fn landing(m: &Model, at: P3, reach: f64) -> Option<Id> {
    let index = m.wall_index();
    let reach = reach.clamp(0.0, MAX_MM);
    let near = index.runs_near(crate::geom::P2(at[0], at[1]), at[2] - reach - 2.0 * TOL, at[2] + TOL);
    let mut best: Option<(f64, Id)> = None;
    for id in near {
        let Some(e @ Element::CableTray(_)) = m.elements.get(id) else { continue };
        let Some(g) = m.run_geom(e) else { continue };
        let len = g.length();
        if len <= TOL {
            continue;
        }
        let u = sub(g.b, g.a).map(|x| x / len);
        let s = super::fitting::dot(sub(at, g.a), u);
        if s < -TOL || s > len + TOL {
            continue;
        }
        let on = [g.a[0] + u[0] * s, g.a[1] + u[1] * s, g.a[2] + u[2] * s];
        let across = ((at[0] - on[0]).powi(2) + (at[1] - on[1]).powi(2)).sqrt();
        let top = on[2] + g.depth / 2.0;
        let up = at[2] - top;
        if across <= g.width / 2.0 + TOL && up >= -TOL && up <= reach + TOL {
            let key = up.abs() + across * 1e-6;
            if best.is_none_or(|(k, _)| key < k) {
                best = Some((key, id));
            }
        }
    }
    best.map(|(_, id)| id)
}

/// A conduit's bend in the run (`RoutingPreference::bend_in_run`), as one of its two conduits holds it: the code's radius
/// for its size, the angle it turns (degrees), how far its straight stops short of the corner (R·tan(θ/2)), and its half of
/// the arc, from where its straight stops to the arc's middle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bend {
    pub radius: f64,
    pub angle: f64,
    pub cut: f64,
    centre: P3,
    from: P3,
    mid: P3,
}

impl Bend {
    /// Its half of the arc's length, which its conduit's length counts.
    pub fn half_length(&self) -> f64 {
        self.radius * self.angle.to_radians() / 2.0
    }

    /// Its half of the arc as `n` + 1 points, from where its conduit's straight stops to the arc's middle.
    pub fn half_arc(&self, n: usize) -> Vec<P3> {
        let n = n.clamp(1, 64);
        let (u, v) = (sub(self.from, self.centre), sub(self.mid, self.centre));
        let half = (self.angle / 2.0).to_radians();
        // v's part square to u, so the arc turns from u toward v in their plane.
        let ul = super::fitting::dot(u, u).sqrt().max(1e-12);
        let un = u.map(|x| x / ul);
        let along = super::fitting::dot(v, un);
        let w = [v[0] - un[0] * along, v[1] - un[1] * along, v[2] - un[2] * along];
        let wl = super::fitting::dot(w, w).sqrt().max(1e-12);
        let wn = w.map(|x| x / wl);
        (0..=n)
            .map(|k| {
                let a = half * k as f64 / n as f64;
                let (s, c) = a.sin_cos();
                std::array::from_fn(|i| self.centre[i] + self.radius * (un[i] * c + wn[i] * s))
            })
            .collect()
    }
}

fn unit3(v: P3) -> P3 {
    let l = super::fitting::dot(v, v).sqrt();
    if l > 1e-12 { v.map(|x| x / l) } else { [0.0; 3] }
}

/// The bends conduit `id` holds at its start and at its end: where its type's preference bends in the run, one other conduit
/// of such a type ends there (no fitting, no component's connector), the two turn by more than a straight's give, and the
/// code gives a radius for their size whose take-off leaves both their stubs.
pub fn bends(m: &Model, id: Id) -> [Option<Bend>; 2] {
    let mut out = [None, None];
    let Some(code) = bending(m, id) else { return out };
    let Some(g) = m.elements.get(id).and_then(|e| m.run_geom(e)) else { return out };
    let len = g.length();
    if len <= TOL {
        return out;
    }
    let ports = m.ports();
    for (k, slot) in out.iter_mut().enumerate() {
        let (here, there) = if k == 0 { (g.a, g.b) } else { (g.b, g.a) };
        let near = ports.near(here);
        if near.iter().any(|p| matches!(p.end, super::ports::End::Connector(_)) && p.carrier == super::Carrier::Conduit) {
            continue;
        }
        let others: Vec<_> = near.iter().filter(|p| p.id != id && p.carrier == super::Carrier::Conduit).collect();
        let [other] = others.as_slice() else { continue };
        if bending(m, other.id).is_none() {
            continue;
        }
        let Some(og) = m.elements.get(other.id).and_then(|e| m.run_geom(e)) else { continue };
        let olen = og.length();
        let far = if super::fitting::dist(og.a, here) <= super::fitting::dist(og.b, here) { og.b } else { og.a };
        let (d1, d2) = (unit3(sub(there, here)), unit3(sub(far, here)));
        let turn = super::fitting::dot(d1, d2.map(|x| -x)).clamp(-1.0, 1.0).acos().to_degrees();
        if !(super::solve::STRAIGHT..=180.0 - super::solve::STRAIGHT).contains(&turn) {
            continue;
        }
        let Some(radius) = code.radius(g.width.max(og.width)) else { continue };
        let cut = radius * (turn / 2.0).to_radians().tan();
        if cut + super::solve::MIN_STUB > len || cut + super::solve::MIN_STUB > olen {
            continue;
        }
        let b = unit3([d1[0] + d2[0], d1[1] + d2[1], d1[2] + d2[2]]);
        let reach = radius / (turn / 2.0).to_radians().cos();
        let centre = std::array::from_fn(|i| here[i] + b[i] * reach);
        let from = std::array::from_fn(|i| here[i] + d1[i] * cut);
        let mid = std::array::from_fn(|i| centre[i] - b[i] * radius);
        *slot = Some(Bend { radius, angle: turn, cut, centre, from, mid });
    }
    out
}

/// The code's conduit bends, where conduit `id` bends in the run: a routed conduit, joined and drawn by BIMCraft, whose
/// type's preference says `bend_in_run`.
fn bending(m: &Model, id: Id) -> Option<std::sync::Arc<ConduitBends>> {
    let e = m.elements.get(id)?;
    let Element::Conduit(r) = e else { return None };
    if !r.join || r.imported.is_some() {
        return None;
    }
    let pref = m.run_type(e)?.routing.as_ref()?;
    pref.bend_in_run.then(|| m.rules::<ConduitBends>())
}
