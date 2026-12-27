//! What a front end needs to draw with routing (WP15): the runs and fittings a draw tool's next click would make, worked out
//! by the same command and the same solver step the click runs ([`preview`]); a selected fitting's `+` and `−` grips
//! ([`grips`]); and the open ends Show Disconnects marks ([`open_ends`]). The desktop only draws what these say.

use std::collections::BTreeSet;

use super::Size;
use std::sync::Arc;

use serde_json::Value;

use super::exchange::{Port, joined, ports};
use super::{Carrier, Part};
use crate::engine::Session;
use crate::geom::P2;
use crate::model::{Element, Id, Model};

/// What a click would make: the runs it adds or changes (a main split at a tee), the fittings the solver would place or
/// change, and what it would warn of that the model doesn't already.
#[derive(Clone, Debug, Default)]
pub struct Placed {
    pub runs: Vec<Element>,
    pub fittings: Vec<Element>,
    pub warnings: Vec<String>,
}

/// What running `command` with `params` on `m` would make, without changing `m`: the command is run, with the solver step
/// after it, on a copy (a session of its own, which shares what it doesn't change), and what differs is read off it. The
/// command's own error where it would be refused.
pub fn preview(m: &Arc<Model>, command: &str, params: &Value) -> Result<Placed, String> {
    let mut s = Session::new();
    s.model = Arc::clone(m);
    let reply = s.execute(command, params)?;
    let after = &s.model;
    let mut out = Placed::default();
    for (id, e) in after.elements.iter() {
        if m.elements.get(*id) == Some(e) {
            continue;
        }
        match e {
            Element::Component(c) if c.fitting.is_some() => out.fittings.push(e.clone()),
            e if super::preference::routed(e).is_some() => out.runs.push(e.clone()),
            _ => {}
        }
    }
    // What the solver step said of the joints the command touched: never a look over the whole model, which a preview
    // made at each move of the pointer can't afford.
    out.warnings = reply["fittings"]["warnings"]
        .as_array()
        .into_iter()
        .flatten()
        .chain(reply["warnings"].as_array().into_iter().flatten())
        .filter_map(|w| w.as_str().map(String::from))
        .collect();
    Ok(out)
}

/// A selected fitting's grip: where it stands (the fitting's joint, in plan), the way from there it is drawn (a unit vector
/// in plan; the front end puts it a few pixels along), and whether it upgrades (`+`) or downgrades (`−`) the fitting through
/// `fitting {id, upgrade | downgrade}`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grip {
    pub at: P2,
    pub toward: P2,
    pub upgrade: bool,
}

/// The grips fitting `id` has, as Revit's: an elbow a `+` on the outside of its bend (where a tee's branch would go); a tee
/// a `+` across from its branch, and a `−` on its branch's side while a connector is open; a cross a `−` while one is open.
/// None for anything else.
pub fn grips(m: &Model, id: Id) -> Vec<Grip> {
    let Some(Element::Component(c)) = m.elements.get(id) else { return Vec::new() };
    let Some(fit) = &c.fitting else { return Vec::new() };
    let Some(role) = m.families.get(&c.family).and_then(|f| f.routing.as_ref()) else { return Vec::new() };
    let node = super::fitting::node_of(m, c);
    let at = P2(node[0], node[1]);
    // The ways out of the joint to its connectors, in plan.
    let ways: Vec<P2> = m
        .component_connectors(c)
        .into_iter()
        .filter_map(|(_, p, _)| p)
        .map(|p| P2(p[0] - node[0], p[1] - node[1]))
        .map(|d| if d.length() > 1e-6 { d * (1.0 / d.length()) } else { P2(0.0, 0.0) })
        .collect();
    let open = fit.joins.iter().any(Option::is_none);
    let sum = ways.iter().fold(P2(0.0, 0.0), |s, d| s + *d);
    let away = |d: P2| -> P2 {
        let l = d.length();
        if l > 1e-6 { d * (-1.0 / l) } else { P2(0.0, 1.0) }
    };
    match role.part {
        Part::Elbow => vec![Grip { at, toward: away(sum), upgrade: true }],
        Part::Tee | Part::Wye => {
            // Its branch is the way the others don't cancel: the sum of the three is it.
            let branch = away(sum) * -1.0;
            let mut out = vec![Grip { at, toward: branch * -1.0, upgrade: true }];
            if open {
                out.push(Grip { at, toward: branch, upgrade: false });
            }
            out
        }
        Part::Cross if open => vec![Grip { at, toward: away(sum), upgrade: false }],
        _ => Vec::new(),
    }
}

/// The open ends of `carrier`'s runs and connectors on level `level` (any carrier and level where none is given): ports no
/// other port of the carrier meets, what Show Disconnects marks. A fixture's connector counts only where its carrier has
/// runs on that level, so a project with no pipes isn't covered in marks.
pub fn open_ends(m: &Model, carrier: Option<Carrier>, level: Option<Id>) -> Vec<Port> {
    let all = ports(m);
    let mut taken = vec![false; all.len()];
    for (i, j) in joined(&all) {
        taken[i] = true;
        taken[j] = true;
    }
    // A conduit's end on a cable tray's top is carried on by the tray (WP19), and one bent in the run joins the next.
    for (i, p) in all.iter().enumerate() {
        if p.carrier == Carrier::Conduit && !taken[i] && m.elements.get(p.owner).and_then(super::preference::routed).is_some() {
            let reach = m.elements.get(p.owner).and_then(|e| m.run_geom(e)).map_or(0.0, |g| g.width / 2.0);
            // A bend in the run joins its two conduits' ends where their straights stop.
            let bent = super::carriers::bends(m, p.owner).get(p.index).is_some_and(Option::is_some);
            taken[i] = bent || super::carriers::landing(m, p.at, reach).is_some();
        }
    }
    // An irrigation valve stands level: on a slope the ends of the pipe it parts lie a little over and under its own, and are
    // joined to it all the same (`irrigation::zones::REACH`).
    for (i, v) in all.iter().enumerate() {
        if taken[i] || crate::irrigation::zones::valve_kind(m, v.owner).is_none() {
            continue;
        }
        let meets = |j: usize, p: &Port| {
            let run = m.elements.get(p.owner).is_some_and(|e| e.run().is_some());
            !taken[j] && run && p.carrier == v.carrier && super::fitting::dist(p.at, v.at) <= crate::irrigation::zones::REACH
        };
        if let Some(j) = all.iter().enumerate().position(|(j, p)| meets(j, p)) {
            (taken[i], taken[j]) = (true, true);
        }
    }
    // What stands over an irrigation pipe is joined to it by a swing joint, and closes the pipe's end it stands over.
    let feet = crate::irrigation::stands::feet(m);
    if !feet.is_empty() {
        let near = |p: &Port| feet.values().any(|f| super::fitting::dist(*f, p.at) <= crate::irrigation::stands::BESIDE);
        for (i, p) in all.iter().enumerate().filter(|(_, p)| p.carrier == Carrier::Pipe) {
            taken[i] |= match m.elements.get(p.owner) {
                Some(Element::Component(_)) => feet.contains_key(&(p.owner, p.index)),
                Some(e) => e.category() == crate::irrigation::PIPE && !taken[i] && near(p),
                None => false,
            };
        }
    }
    let level = level.map(|l| m.guid(l));
    let on = |p: &Port| level.is_none_or(|l| p.level == l) && carrier.is_none_or(|c| p.carrier == c);
    let routed: BTreeSet<Carrier> =
        all.iter().filter(|p| on(p) && m.elements.get(p.owner).and_then(super::preference::routed).is_some()).map(|p| p.carrier).collect();
    all.into_iter().zip(taken).filter(|(p, t)| !t && on(p) && routed.contains(&p.carrier)).map(|(p, _)| p).collect()
}

/// The most sizes [`sizes`] lists: a rectangular segment's widths by its depths can be many.
pub const MAX_LISTED: usize = 400;

/// The sizes a run of `category` type `type_name` may take, in its routing preference's order (its segments', each in its
/// range), each once: what a draw tool's Size list offers. Empty for a type without a preference, which is one size.
pub fn sizes(m: &Model, category: &str, type_name: &str) -> Vec<Size> {
    let Some(carrier) = Carrier::of(category) else { return Vec::new() };
    let Some(pref) = m.types.runs.get(category).and_then(|ts| ts.get(type_name)).and_then(|t| t.routing.as_ref()) else {
        return Vec::new();
    };
    let segments = m.segments(carrier);
    let mut out: Vec<Size> = Vec::new();
    for r in &pref.segments {
        let Some(seg) = segments.get(&r.segment) else { continue };
        let found: Vec<Size> = if seg.round() {
            seg.sizes.iter().filter(|z| r.holds(z.dn)).map(|z| Size::Round { dn: z.dn }).collect()
        } else {
            seg.widths
                .iter()
                .flat_map(|w| seg.depths.iter().map(move |d| Size::Rect { width: *w, depth: *d }))
                .filter(|z| match z {
                    Size::Rect { width, .. } => r.holds(*width),
                    Size::Round { dn } => r.holds(*dn),
                })
                .collect()
        };
        for z in found {
            if out.len() >= MAX_LISTED {
                return out;
            }
            if !out.contains(&z) {
                out.push(z);
            }
        }
    }
    out
}

/// What a run of `carrier` drawn from `p` on level `level` takes from what it starts on (Revit's Inherit Elevation and
/// Inherit Size): the height of the run end or the connector of the carrier standing there, over the level (its centre's),
/// and the size of that run, or the connector's nominal one. None where nothing of the carrier stands within the model's
/// tolerance.
pub fn inherited(m: &Model, level: Id, p: P2, carrier: Carrier) -> Option<(f64, Option<Size>)> {
    let guid = m.guid(level);
    let base = m.elevation(guid);
    let port = ports(m).into_iter().find(|q| q.carrier == carrier && P2(q.at[0], q.at[1]).dist(p) <= crate::model::TOL)?;
    let size = match m.elements.get(port.owner)? {
        Element::Component(c) => m.component_connectors(c).get(port.index).and_then(|(v, ..)| v.size).map(|dn| Size::Round { dn }),
        e => super::preference::routed(e).and_then(|(_, r)| r.size),
    };
    Some((port.at[2] - base, size))
}

/// Generate Layout's solutions for `params` (`generate_layout`'s, without `apply`) on `m`, without changing it: each
/// solution's polylines, its main first. The command's own error where it would be refused.
pub fn layouts(m: &Arc<Model>, params: &Value) -> Result<Vec<Vec<Vec<crate::view3d::P3>>>, String> {
    let mut p = params.clone();
    if let Some(o) = p.as_object_mut() {
        o.remove("apply");
    }
    let mut s = Session::new();
    s.model = Arc::clone(m);
    let reply = s.execute("generate_layout", &p)?;
    let point = |v: &Value| -> Option<crate::view3d::P3> {
        let a = v.as_array()?;
        Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2)?.as_f64()?])
    };
    Ok(reply["solutions"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|sol| {
            sol["segments"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|line| line.as_array().into_iter().flatten().filter_map(point).collect())
                .collect()
        })
        .collect())
}

/// The run type of `carrier` a tool starts with for connectors carrying `domain` (`waste`, `supply_air`…): the first whose
/// routing preference has a rule for that domain; for what drains (a domain the plumbing code gives a least slope), else
/// the first with drainage rules (by the direction of flow, a sanitary tee where a branch drops); else the first with a
/// routing preference that has none of those, else the first with one, else the first.
pub fn type_for(m: &Model, carrier: Carrier, domain: Option<&str>) -> Option<String> {
    let types = m.types.runs.get(carrier.category())?;
    let rules = |t: &crate::model::RunType| -> Vec<super::When> {
        t.routing
            .as_ref()
            .map(|p| p.groups().iter().flat_map(|(_, r)| r.iter().filter_map(|x| x.when.clone())).collect())
            .unwrap_or_default()
    };
    let drains = carrier == Carrier::Pipe
        && domain.is_some_and(|d| [40.0, 100.0, 150.0].iter().any(|dn| m.rules::<super::dwv::PipeSlopes>().least(d, *dn).is_some()));
    let named = |t: &crate::model::RunType| domain.is_some_and(|d| rules(t).iter().any(|w| w.domain.iter().any(|x| x == d)));
    let dwv = |t: &crate::model::RunType| rules(t).iter().any(|w| w.from.is_some() || w.to.is_some());
    types
        .iter()
        .find(|(_, t)| named(t))
        .or_else(|| types.iter().find(|(_, t)| drains && dwv(t)))
        .or_else(|| types.iter().find(|(_, t)| t.routing.is_some() && !drains && rules(t).is_empty()))
        .or_else(|| types.iter().find(|(_, t)| t.routing.is_some()))
        .or_else(|| types.iter().next())
        .map(|(n, _)| n.clone())
}
