//! Whether the irrigation works: each zone's flow against its source's, how fast its water runs, the pressure left at its
//! worst head, and what is joined wrong (`irrigation_check`); and the smallest pipes that carry it (`irrigation_size`).
//!
//! **Pressure** goes down from the source's along each way: by Hazen-Williams in each pipe, with its segment's C and bore
//! ([`crate::hydrant`]'s form of it), and by the height climbed. Valves' and fittings' own losses are not counted, which the
//! reply says.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::head::Head;
use super::zones::{self, Water, Zone};
use crate::model::{Element, Id, Model};
use crate::routing::Carrier;
use crate::routing::preference::Size;

/// The irrigation code's limits (`plumbing.irrigation_limits`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    /// The fastest water may run in an irrigation pipe, m/s.
    pub max_velocity_m_s: f64,
}

impl Default for Limits {
    fn default() -> Self {
        Limits { max_velocity_m_s: f64::INFINITY }
    }
}

impl crate::codes::Section for Limits {
    const DISCIPLINE: crate::codes::Discipline = crate::codes::Discipline::Plumbing;
    const KEY: &'static str = "irrigation_limits";
    fn check(&self) -> Result<(), String> {
        if !self.max_velocity_m_s.is_finite() || !(0.1..=20.0).contains(&self.max_velocity_m_s) {
            return Err("irrigation limits: `max_velocity_m_s` is 0.1 to 20 m/s".into());
        }
        Ok(())
    }
}

/// 1 m of water, kPa.
const KPA_PER_M: f64 = 9.80665;

/// How fast `q` L/min runs in a bore of `d` mm, m/s.
pub fn velocity(q: f64, d: f64) -> f64 {
    if d <= 0.0 { 0.0 } else { crate::hydrant::speed(q, d) }
}

/// What `q` L/min loses in `length` mm of a bore of `d` mm with Hazen-Williams' `c`, kPa.
pub fn loss_kpa(q: f64, d: f64, c: f64, length: f64) -> f64 {
    if q <= 0.0 || d <= 0.0 || c <= 0.0 { 0.0 } else { crate::hydrant::hazen_j(q, c, d) * length / 1000.0 * KPA_PER_M }
}

/// Run `id`'s bore, mm, and its segment's Hazen-Williams C.
pub fn bore(m: &Model, id: Id) -> Option<(f64, Option<f64>)> {
    let e = m.elements.get(id)?;
    let (r, t) = (e.run()?, m.run_type(e)?);
    let section = m.run_section(r, t);
    let segments = m.segments(Carrier::Pipe);
    let found = section
        .dn
        .zip(t.routing.as_ref())
        .and_then(|(dn, p)| p.segment_for(&segments, dn).and_then(|(_, s)| Some((s.inside(dn)?, s.hazen_williams_c))));
    Some(found.unwrap_or((section.width, None)))
}

/// Something wrong with the irrigation.
#[derive(Clone, Debug, PartialEq)]
pub struct Fault {
    pub kind: &'static str,
    pub elements: Vec<Id>,
    pub message: String,
}

/// A zone as the check finds it.
#[derive(Clone, Debug, PartialEq)]
pub struct Checked {
    pub zone: Zone,
    pub available: Option<f64>,
    /// How many of the zone's heads, at their mean flow, the source can run.
    pub max_sprinklers: Option<usize>,
    /// The pipe its water runs fastest in, from the source down.
    pub fastest: Option<(Id, f64)>,
    /// The head with the least pressure over what it needs: the head, its pressure and what it needs, kPa.
    pub worst: Option<(Id, f64, Option<f64>)>,
    pub faults: Vec<Fault>,
}

fn head(m: &Model, id: Id) -> Option<Head> {
    let Some(Element::Component(c)) = m.elements.get(id) else { return None };
    Head::of(m.families.get(&c.family)?, c)
}

/// The pressure at each node of `w`, kPa, where its source says one and every pipe on its way has a C.
fn pressures(w: &Water, bores: &BTreeMap<Id, (f64, Option<f64>)>) -> Vec<Option<f64>> {
    let given: BTreeMap<Id, f64> = w.sources.iter().filter_map(|s| Some((s.id, s.pressure_kpa?))).collect();
    let mut out: Vec<Option<f64>> = w.fed.iter().map(|s| s.and_then(|s| given.get(&s).copied())).collect();
    for s in &w.steps {
        let climbed = (w.nodes[s.to][2] - w.nodes[s.from][2]) / 1000.0 * KPA_PER_M;
        let lost = match (s.element.and_then(|e| bores.get(&e)), s.length) {
            (Some((d, Some(c))), Some(l)) => Some(loss_kpa(s.flow_l_min, *d, *c, l)),
            (Some((_, None)), Some(_)) => None,
            _ => Some(0.0),
        };
        out[s.to] = out[s.from].zip(lost).map(|(p, lost)| p - lost - climbed);
    }
    out
}

/// Each zone checked, and what is wrong with the rest.
pub fn check(m: &Model) -> Result<(Vec<Checked>, Vec<Fault>), String> {
    let w = m.irrigation()?;
    let limit = m.rules::<Limits>().max_velocity_m_s;
    let bores: BTreeMap<Id, (f64, Option<f64>)> = w.lines.keys().filter_map(|id| Some((*id, bore(m, *id)?))).collect();
    let pressure = pressures(&w, &bores);
    let r1 = |x: f64| (x * 10.0).round() / 10.0;
    let mut faults: Vec<Fault> = Vec::new();
    let mut fault = |kind, elements: Vec<Id>, message: String| {
        if !elements.is_empty() {
            faults.push(Fault { kind, elements, message });
        }
    };
    let speed = |id: &Id, q: f64| bores.get(id).map_or(0.0, |(d, _)| velocity(q, *d));
    let mut zones = Vec::new();
    for z in &w.zones {
        let mut own: Vec<Fault> = Vec::new();
        let mut say = |kind, elements: Vec<Id>, message: String| own.push(Fault { kind, elements, message });
        let available = z.source.and_then(|s| w.sources.iter().find(|x| x.id == s)).and_then(|s| s.flow_l_min);
        let n = z.heads.len();
        let heads: Vec<Head> = z.heads.iter().filter_map(|id| head(m, *id)).collect();
        let drawn: f64 = heads.iter().filter_map(Head::flow_l_min).sum();
        // The heads left once the drip lines have theirs, at the heads' mean flow.
        let max_sprinklers = available.filter(|_| n > 0 && drawn > 0.0).map(|q| {
            let left = (q - (z.flow_l_min - drawn).max(0.0)).max(0.0);
            (left / (drawn / n as f64) + 1e-9).floor() as usize
        });
        if z.source.is_none() {
            say("no_source", vec![z.valve], format!("{}: no source feeds its valve", z.name));
        }
        if n == 0 && z.drip.is_empty() {
            say("empty_zone", vec![z.valve], format!("{}: no sprinkler or drip line is after its valve", z.name));
        }
        if let Some(q) = available.filter(|q| z.flow_l_min > q + 1e-6) {
            let fit = max_sprinklers.map_or(String::new(), |k| format!("; it can run {k} of its {n} sprinklers at once"));
            say(
                "over_source_flow",
                vec![z.valve],
                format!("{}: it needs {} L/min and its source gives {}{fit}", z.name, r1(z.flow_l_min), r1(q)),
            );
        }
        let mut kinds: Vec<&str> = heads.iter().map(|h| h.kind.as_str()).collect();
        if !z.drip.is_empty() {
            kinds.push("drip line");
        }
        kinds.sort_unstable();
        kinds.dedup();
        if kinds.len() > 1 {
            say(
                "mixed_heads",
                z.heads.iter().chain(&z.drip).copied().collect(),
                format!(
                    "{}: {} give water at different rates: put each in a zone of its own",
                    z.name,
                    kinds.join(" and ").replace('_', " ")
                ),
            );
        }
        let mine = |l: &zones::Line| l.zone == Some(z.valve);
        let fastest =
            w.lines.iter().filter(|(_, l)| mine(l)).map(|(id, l)| (*id, speed(id, l.flow_l_min))).max_by(|a, b| a.1.total_cmp(&b.1));
        let short = |id: &Id| {
            let p = w.at.get(id).and_then(|n| pressure[*n])?;
            Some((*id, p, head(m, *id).and_then(|h| h.pressure_kpa)))
        };
        let worst = z.heads.iter().filter_map(short).min_by(|a, b| (a.1 - a.2.unwrap_or(0.0)).total_cmp(&(b.1 - b.2.unwrap_or(0.0))));
        if let Some((id, p, Some(need))) = worst.filter(|(_, p, need)| need.is_some_and(|n| *p < n)) {
            say("low_pressure", vec![id], format!("{}: sprinkler {id} has {} kPa and needs {}", z.name, r1(p), r1(need)));
        }
        zones.push(Checked { zone: z.clone(), available, max_sprinklers, fastest, worst, faults: own });
    }
    for (id, l) in &w.lines {
        let v = speed(id, l.flow_l_min);
        if v > limit + 1e-9 {
            let what = format!("pipe {id}: its water runs at {:.2} m/s with {} L/min, over {limit} m/s", v, r1(l.flow_l_min));
            fault("too_fast", vec![*id], what);
        }
    }
    fault("unconnected", w.unconnected.clone(), format!("{} sprinklers are joined to no valve and no source", w.unconnected.len()));
    // A head whose way down passes no zone valve; after a master valve, it is the master that runs it.
    let bare: Vec<Id> = w.heads.iter().filter(|(_, z)| z.is_none()).map(|(id, _)| *id).collect();
    let (mut mastered, mut loose) = (Vec::new(), Vec::new());
    let after = zones::after_masters(m, &w);
    for id in bare {
        if w.at.get(&id).is_some_and(|n| after[*n]) { mastered.push(id) } else { loose.push(id) }
    }
    fault(
        "master_feeds_sprinklers",
        mastered.clone(),
        format!("{} sprinklers are after a master valve with no zone valve between: a master valve controls zone valves", mastered.len()),
    );
    fault("no_valve", loose.clone(), format!("{} sprinklers have no zone valve before them", loose.len()));
    fault("zones_joined", w.joining.clone(), "pipes join two zones after their valves: each would water the other".into());
    fault("backwards", w.backwards.clone(), "valves are fed by their outlets: turn them round".into());
    for (id, valves) in &w.boxes {
        let holds = capacity(m, *id);
        if let Some(most) = holds.filter(|h| valves.len() > *h) {
            fault("box_full", vec![*id], format!("valve box {id} holds {most} valves and has {}", valves.len()));
        }
    }
    Ok((zones, faults))
}

/// How many valves box `id` holds.
pub fn capacity(m: &Model, id: Id) -> Option<usize> {
    let Some(Element::Component(c)) = m.elements.get(id) else { return None };
    let x = crate::plants::generic::number(m.families.get(&c.family)?, c, zones::CAPACITY)?;
    (x.is_finite() && x >= 0.0).then_some(x.min(1e6) as usize)
}

impl Checked {
    pub fn json(&self) -> Value {
        let r = |x: f64| (x * 100.0).round() / 100.0;
        let z = &self.zone;
        json!({
            "zone": z.name, "valve": z.valve, "master": z.master, "box": z.valve_box, "source": z.source,
            "sprinklers": z.heads.len(), "heads": z.heads, "drip_lines": z.drip, "drip_m": r(z.drip_m),
            "flow_l_min": r(z.flow_l_min), "available_l_min": self.available.map(r), "max_sprinklers": self.max_sprinklers,
            "max_velocity_m_s": self.fastest.map(|(_, v)| r(v)), "fastest_pipe": self.fastest.map(|(id, _)| id),
            "worst_head": self.worst.map(|(id, p, need)| json!({"id": id, "pressure_kpa": r(p), "needs_kpa": need.map(r)})),
            "ok": self.faults.is_empty(), "faults": faults_json(&self.faults),
        })
    }
}

pub fn faults_json(faults: &[Fault]) -> Vec<Value> {
    faults.iter().map(|f| json!({"kind": f.kind, "elements": f.elements, "message": f.message})).collect()
}

/// The smallest of irrigation pipe `id`'s sizes that carries `q` L/min no faster than `limit` m/s, else its largest; none for
/// a type of one size, as a drip line's.
pub fn size_for(m: &Model, id: Id, q: f64, limit: f64) -> Option<(f64, f64)> {
    let e = m.elements.get(id)?;
    let t = m.run_type(e)?;
    let p = t.routing.as_ref()?;
    let segments = m.segments(Carrier::Pipe);
    let mut sizes: Vec<(f64, f64)> = crate::routing::tools::sizes(m, e.category(), &e.run()?.type_name)
        .into_iter()
        .filter_map(|s| if let Size::Round { dn } = s { Some((dn, p.segment_for(&segments, dn)?.1.inside(dn)?)) } else { None })
        .collect();
    if t.drip.is_some() || sizes.len() < 2 {
        return None;
    }
    sizes.sort_by(|a, b| a.1.total_cmp(&b.1));
    let (dn, d) = sizes.iter().find(|(_, d)| velocity(q, *d) <= limit + 1e-9).or(sizes.last()).copied()?;
    Some((dn, velocity(q, d)))
}
