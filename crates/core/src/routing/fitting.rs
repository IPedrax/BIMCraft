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
    // Along its first and its last stretch where it follows the ground: a fitting stands at an end, on that stretch's line.
    let Some(course) = crate::irrigation::follow::course(m, e) else { return out };
    let len = crate::irrigation::follow::length(&course);
    if len <= 1e-9 {
        return out;
    }
    let [start, end] = crate::irrigation::follow::ways(&course).map(|w| w.map(|x| -x));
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
            let (s, back) = (dot(sub(at, g.a), start), dot(sub(at, g.b), end));
            // The nearer end is the one it joins; its cut runs from there into the run.
            let (k, cut) = if s <= back { (0, s) } else { (1, back) };
            let cut = cut.clamp(0.0, len);
            out[k] = Some(out[k].map_or(cut, |c: f64| c.max(cut)));
        }
    }
    // A conduit bent in the run stops its straight where its bend starts.
    if matches!(e, Element::Conduit(_)) {
        for (k, b) in super::carriers::bends(m, id).into_iter().enumerate() {
            if let (None, Some(b)) = (out[k], b) {
                out[k] = Some(b.cut.min(len));
            }
        }
    }
    out
}

/// Run `id`'s length between its fittings' connectors: its line less the two cuts ([`cuts`]). A conduit bent in the run
/// counts its half of each bend's arc; a run that follows the ground is measured along it.
pub fn cut_length(m: &Model, id: Id) -> Option<f64> {
    let e = m.elements.get(id)?;
    let g = m.run_geom(e)?;
    // A beam meets no fitting, and a bowed one runs along its arc.
    if matches!(e, Element::Beam(_)) {
        return Some(m.member_length(e));
    }
    let [a, b] = cuts(m, id);
    // One that follows the ground runs along it: its line less its cuts, measured along the ground.
    if let Some(path) = crate::irrigation::follow::path(m, id, e) {
        return Some(crate::irrigation::follow::length(&path));
    }
    let arcs = if matches!(e, Element::Conduit(_)) {
        super::carriers::bends(m, id).iter().flatten().map(super::carriers::Bend::half_length).sum()
    } else {
        0.0
    };
    Some((g.length() - a - b).max(0.0) + arcs)
}

/// Run `id`'s geometry as it is drawn: its line cut back to the fittings at its ends, and which of its ends are fitted.
pub fn drawn(m: &Model, id: Id, g: &crate::runs::Geom) -> (crate::runs::Geom, [bool; 2]) {
    let ends = cut_ends(m, id);
    if ends == [None, None] {
        return (*g, [false, false]);
    }
    if let Some(path) = m.elements.get(id).and_then(|e| crate::irrigation::follow::path(m, id, e))
        && let [a, .., b] = path.as_slice()
    {
        return (crate::runs::Geom { a: *a, b: *b, ..*g }, ends.map(|c| c.is_some()));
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

/// A nominal size as a schedule writes it: `50` for a round one, `400x200` for a rectangular one.
fn size_text(s: &super::Size) -> String {
    let n = |x: f64| format!("{}", (x * 100.0).round() / 100.0 + 0.0);
    match s {
        super::Size::Round { dn } => n(*dn),
        super::Size::Rect { width, depth } => format!("{}x{}", n(*width), n(*depth)),
    }
}

/// What a schedule and a tag say of fitting `c` (WP13): its `part` and its `carrier` (in the project's language), its
/// `size` ("50 mm", "400x200", "50–40 mm" for a reducer: each connector's run's nominal size in order, once where all are
/// one), its `angle` (degrees, where its contract has one) and the `system` of the first run it joins that has one. None
/// for a component that is no fitting: one whose family has no fitting contract and which names no runs.
pub fn described(m: &Model, c: &Component) -> Option<serde_json::Map<String, serde_json::Value>> {
    use serde_json::json;
    let f = m.families.get(&c.family)?;
    let role = f.routing.as_ref();
    if role.is_none() && c.fitting.is_none() {
        return None;
    }
    let mut out = serde_json::Map::new();
    let capital = |w: &str| {
        let mut ch = w.chars();
        ch.next().map(|first| first.to_uppercase().collect::<String>() + ch.as_str()).unwrap_or_default()
    };
    let carrier = role.map(|r| r.carrier).or_else(|| f.category.fitting_of());
    if let Some(r) = role {
        out.insert("part".into(), json!(m.language.word(&capital(r.part.word()))));
    }
    if let Some(cr) = carrier {
        let noun = cr.noun().split(' ').map(capital).collect::<Vec<_>>().join(" ");
        out.insert("carrier".into(), json!(m.language.word(&noun)));
    }
    let values = m.component_values(f, c).ok();
    let number = |name: &str| match values.as_ref().and_then(|v| v.get(name)) {
        Some(crate::family::Val::Number(x)) if x.is_finite() => Some(*x),
        _ => None,
    };
    if let Some(a) = role.and_then(|r| r.angle.as_deref()).and_then(number) {
        out.insert("angle".into(), json!((a * 100.0).round() / 100.0 + 0.0));
    }
    // Each connector's run's size: its own where it has one, else its section's; where it joins none, the contract's
    // size parameters' values.
    let runs: Vec<Option<&Element>> = c
        .fitting
        .as_ref()
        .map(|fit| fit.joins.iter().map(|g| g.and_then(|g| m.elements.id(g)).and_then(|id| m.elements.get(id))).collect())
        .unwrap_or_default();
    let mut sizes: Vec<(String, bool)> = Vec::new();
    for (k, e) in runs.iter().enumerate() {
        let from_run = e.and_then(|e| {
            let (r, g) = (e.run()?, m.run_geom(e)?);
            Some(match r.size {
                Some(s) => (size_text(&s), matches!(s, super::Size::Round { .. })),
                None if g.round => (size_text(&super::Size::Round { dn: g.width }), true),
                None => (size_text(&super::Size::Rect { width: g.width, depth: g.depth }), false),
            })
        });
        let from_contract = || {
            let ps = role?.sizes.get(k)?;
            let xs: Vec<f64> = ps.iter().filter_map(|p| number(p)).collect();
            match xs.as_slice() {
                [d] => Some((size_text(&super::Size::Round { dn: *d }), true)),
                [w, d] => Some((size_text(&super::Size::Rect { width: *w, depth: *d }), false)),
                _ => None,
            }
        };
        if let Some(s) = from_run.or_else(from_contract) {
            sizes.push(s);
        }
    }
    if runs.is_empty() {
        for k in 0..role.map_or(0, |r| r.sizes.len()) {
            let ps = role.and_then(|r| r.sizes.get(k)).cloned().unwrap_or_default();
            let xs: Vec<f64> = ps.iter().filter_map(|p| number(p)).collect();
            match xs.as_slice() {
                [d] => sizes.push((size_text(&super::Size::Round { dn: *d }), true)),
                [w, d] => sizes.push((size_text(&super::Size::Rect { width: *w, depth: *d }), false)),
                _ => {}
            }
        }
    }
    if !sizes.is_empty() {
        let round = sizes.iter().all(|(_, r)| *r);
        let text = if sizes.iter().all(|(s, _)| *s == sizes[0].0) {
            sizes[0].0.clone()
        } else {
            sizes.iter().map(|(s, _)| s.as_str()).collect::<Vec<_>>().join("–")
        };
        out.insert("size".into(), json!(if round { format!("{text} mm") } else { text }));
    }
    if let Some((_, sys)) = m.fitting_system(c) {
        out.insert("system".into(), json!(sys));
    }
    Some(out)
}
