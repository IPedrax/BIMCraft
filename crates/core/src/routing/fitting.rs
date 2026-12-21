//! A fitting placed: the runs its connectors join (`Component::fitting`, [`FittingOf`]), the joint it stands at, and how
//! far each run's line is cut back to it.
//!
//! A run's line still runs to its joint's point, as a wall's does (A2): the fitting's take-off cuts only what is drawn,
//! scheduled and exported. [`cuts`] works it out from the fittings that name the run (found through the lookup's
//! referrers, never by a scan), at their connectors' places, so a file holds no take-off that could go stale.

use serde::{Deserialize, Serialize};

use crate::ids::Guid;
use crate::model::{Component, Element, Id, Model};
use crate::view3d::{P3, sub};

/// What a component placed between runs remembers of them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FittingOf {
    /// For each of its family's connectors, in order, the run it joins; none where it is open or meets a component.
    pub joins: Vec<Option<Guid>>,
    /// Placed by the solver, which may change its family, its type and its place as the runs change.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub auto: bool,
    /// Its family and type were chosen by hand (`fitting {id, type}`, an upgrade): the solver keeps them and only sizes it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub kept_type: bool,
}

pub(crate) fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn dist(a: P3, b: P3) -> f64 {
    let d = sub(a, b);
    dot(d, d).sqrt()
}

/// Where fitting component `c`'s family's origin stands in the model: its joint's point, by the contract.
pub fn origin(m: &Model, c: &Component) -> P3 {
    m.component_placement(c).place([0.0; 3])
}

/// The joint fitting `c` stands at: the end of a run it joins that its origin stands on (a tap's: the end of its branch,
/// whose origin is on its main's side); its origin where none does, a fitting whose runs have gone or moved off it.
pub fn node_of(m: &Model, c: &Component) -> P3 {
    let o = origin(m, c);
    let Some(f) = &c.fitting else { return o };
    let tap = m.families.get(&c.family).and_then(|f| f.routing.as_ref()).is_some_and(|r| r.part == super::Part::Tap);
    for g in f.joins.iter().flatten() {
        let Some(geom) = m.elements.id(*g).and_then(|id| m.elements.get(id)).and_then(|e| m.run_geom(e)) else { continue };
        let end = if dist(geom.a, o) <= dist(geom.b, o) { geom.a } else { geom.b };
        if tap || dist(end, o) <= crate::model::TOL {
            return end;
        }
    }
    o
}

/// How far run `id`'s line is cut back from its start and from its end by the fittings joined to it there, mm: its
/// connector's place taken onto the run's line. Nothing where no fitting joins it.
pub fn cuts(m: &Model, id: Id) -> [f64; 2] {
    cut_ends(m, id).map(|c| c.unwrap_or(0.0))
}

/// [`cuts`], none at an end no fitting joins.
pub fn cut_ends(m: &Model, id: Id) -> [Option<f64>; 2] {
    let mut out = [None; 2];
    let Some(e) = m.elements.get(id) else { return out };
    if super::preference::routed(e).is_none() {
        return out;
    }
    let Some(g) = m.run_geom(e) else { return out };
    let Some(guid) = m.elements.guid(id) else { return out };
    let len = g.length();
    if len <= 1e-9 {
        return out;
    }
    let u = sub(g.b, g.a).map(|x| x / len);
    let look = m.lookup();
    for f in look.referrers(&guid) {
        let Some(Element::Component(c)) = m.elements.get(f) else { continue };
        let Some(fit) = &c.fitting else { continue };
        if !fit.joins.contains(&Some(guid)) {
            continue;
        }
        let placed = m.component_connectors(c);
        for (k, j) in fit.joins.iter().enumerate() {
            if *j != Some(guid) {
                continue;
            }
            let Some(at) = placed.get(k).and_then(|p| p.1) else { continue };
            let s = dot(sub(at, g.a), u);
            // The nearer end is the one it joins; its cut runs from there into the run.
            let (k, cut) = if s <= len / 2.0 { (0, s) } else { (1, len - s) };
            let cut = cut.clamp(0.0, len);
            out[k] = Some(out[k].map_or(cut, |c: f64| c.max(cut)));
        }
    }
    out
}

/// Run `id`'s length between its fittings' connectors: its line less the two cuts ([`cuts`]).
pub fn cut_length(m: &Model, id: Id) -> Option<f64> {
    let e = m.elements.get(id)?;
    let g = m.run_geom(e)?;
    let [a, b] = cuts(m, id);
    Some((g.length() - a - b).max(0.0))
}

/// Run `id`'s geometry as it is drawn: its line cut back to the fittings at its ends, and which of its ends are fitted.
pub fn drawn(m: &Model, id: Id, g: &crate::runs::Geom) -> (crate::runs::Geom, [bool; 2]) {
    let ends = cut_ends(m, id);
    if ends == [None, None] {
        return (*g, [false, false]);
    }
    let [a, b] = ends.map(|c| c.unwrap_or(0.0));
    let len = g.length();
    let u = sub(g.b, g.a).map(|x| x / len.max(1e-9));
    let (a, b) = (a.min(len), b.min(len - a.min(len)));
    let mut out = *g;
    out.a = std::array::from_fn(|i| g.a[i] + u[i] * a);
    out.b = std::array::from_fn(|i| g.b[i] - u[i] * b);
    (out, ends.map(|c| c.is_some()))
}

/// What can't be fitting `c` (of family `f`) as it names its runs: one entry for each of its family's connectors, each a
/// run of a carrier, of the family's carrier where it has a fitting contract. Said as `who`.
pub(crate) fn check(m: &Model, who: &str, c: &Component, f: &crate::family::Family) -> Result<(), String> {
    let Some(fit) = &c.fitting else { return Ok(()) };
    if fit.joins.len() != f.connectors.len() {
        return Err(format!(
            "{who}: its fitting names a run for each of its family's {} connectors; it names {}",
            f.connectors.len(),
            fit.joins.len()
        ));
    }
    for (k, g) in fit.joins.iter().enumerate() {
        let Some(g) = g else { continue };
        let Some(e) = m.elements.id(*g).and_then(|id| m.elements.get(id)) else { continue };
        let Some((carrier, _)) = super::preference::routed(e) else {
            return Err(format!(
                "{who}: its connector {} joins {} {g}, which is no pipe, duct, cable tray or conduit",
                k + 1,
                e.category()
            ));
        };
        if let Some(role) = &f.routing
            && role.carrier != carrier
        {
            return Err(format!(
                "{who}: its connector {} joins a {}, but family `{}` is a {} fitting",
                k + 1,
                carrier.noun(),
                c.family,
                role.carrier.noun()
            ));
        }
    }
    Ok(())
}
