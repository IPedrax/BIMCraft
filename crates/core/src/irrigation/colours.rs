//! Irrigation in colours (`graphics {view, irrigation_colors}`): a view's own colouring of the pipes, their fittings, the
//! sprinklers and the valves by zone, valve, size or flow, in place of their systems' colours and under the view's
//! Visibility/Graphics, filters and overrides. A legend lists what each colour is (`legend {kind: irrigation_colors}`).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::zones::{Water, valve_kind};
use crate::model::{Element, Id, Model};
use bimcraft_i18n::msg;

/// The category a legend of these colours has.
pub const LEGEND: &str = "irrigation_colors";

/// What a view colours its irrigation by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum By {
    /// The zone each is in, by its name.
    Zone,
    /// The zone or master valve each is after, the nearest.
    Valve,
    /// Each pipe's nominal diameter.
    Size,
    /// What each pipe carries, in [`BANDS`] equal steps up to the most any does.
    Flow,
}

impl By {
    pub const ALL: [By; 4] = [By::Zone, By::Valve, By::Size, By::Flow];

    /// Its word in the command.
    pub fn key(self) -> &'static str {
        match self {
            By::Zone => "zone",
            By::Valve => "valve",
            By::Size => "size",
            By::Flow => "flow",
        }
    }

    /// What heads its legend, in English.
    pub fn title(self) -> &'static str {
        match self {
            By::Zone => msg!("Zone"),
            By::Valve => msg!("Valve"),
            By::Size => msg!("Size"),
            By::Flow => msg!("Flow"),
        }
    }
}

/// How many steps the flows are told apart in.
const BANDS: usize = 5;

/// Colours told apart on white paper and on the canvas, taken in this order and round again.
const PALETTE: [[u8; 3]; 12] = [
    [31, 119, 180],
    [214, 39, 40],
    [44, 160, 44],
    [255, 127, 14],
    [148, 103, 189],
    [0, 150, 160],
    [227, 26, 140],
    [140, 86, 75],
    [130, 140, 20],
    [70, 70, 200],
    [190, 120, 0],
    [90, 110, 120],
];

/// The rest of the irrigation's pipes: a main before every zone valve, a pipe with no flow. Grey, so that a system's own colour
/// is never taken for a zone's.
const REST: [u8; 3] = [120, 120, 120];

fn picked(i: usize) -> [u8; 3] {
    PALETTE[i % PALETTE.len()]
}

/// The irrigation's colours by one thing: what each colour is, in the legend's order, and each element's.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Colours {
    pub key: Vec<(String, [u8; 3])>,
    pub of: BTreeMap<Id, [u8; 3]>,
}

/// The irrigation of `m` in colours by `by`. A pipe with none (a main before every zone valve, by zone; one with no flow, by
/// flow) is grey, the last row of the key; a sprinkler or a valve with none is left out, and drawn as it is.
pub fn colours(m: &Model, by: By) -> Colours {
    let Ok(w) = m.irrigation() else { return Colours::default() };
    let mut out = match by {
        By::Zone => by_zone(&w),
        By::Valve => by_valve(m, &w),
        By::Size => by_size(m),
        By::Flow => by_flow(m, &w),
    };
    let rest: Vec<Id> =
        m.elements.iter().filter(|(id, e)| e.category() == super::PIPE && !out.of.contains_key(id)).map(|(id, _)| *id).collect();
    if !rest.is_empty() && !out.key.is_empty() {
        let none = match by {
            By::Zone => msg!("No zone"),
            By::Valve => msg!("No valve"),
            By::Size => msg!("No size"),
            By::Flow => msg!("No flow"),
        };
        out.key.push((m.language.word(none).to_string(), REST));
        out.of.extend(rest.into_iter().map(|id| (id, REST)));
    }
    // A fitting is of the first run it joins, as its system is.
    let mut fittings = Vec::new();
    for (id, e) in m.elements.iter() {
        let Element::Component(c) = e else { continue };
        let Some(first) = c.fitting.as_ref().and_then(|f| f.joins.iter().flatten().next()) else { continue };
        if let Some(colour) = m.elements.id(*first).and_then(|r| out.of.get(&r)) {
            fittings.push((*id, *colour));
        }
    }
    out.of.extend(fittings);
    out
}

fn by_zone(w: &Water) -> Colours {
    let mut out = Colours::default();
    let mut valves: BTreeMap<Id, [u8; 3]> = BTreeMap::new();
    for z in &w.zones {
        // Two valves of one name are one zone.
        let colour = match out.key.iter().find(|(n, _)| *n == z.name) {
            Some((_, c)) => *c,
            None => {
                let c = picked(out.key.len());
                out.key.push((z.name.clone(), c));
                c
            }
        };
        valves.insert(z.valve, colour);
        out.of.insert(z.valve, colour);
    }
    let runs = w.lines.iter().map(|(id, l)| (*id, l.zone));
    let heads = w.heads.iter().map(|(id, z)| (*id, *z));
    out.of.extend(runs.chain(heads).filter_map(|(id, z)| Some((id, *valves.get(&z?)?))));
    out
}

fn by_valve(m: &Model, w: &Water) -> Colours {
    let mut out = Colours::default();
    // The nearest zone or master valve each node is after, and each pipe is.
    let mut after: Vec<Option<Id>> = vec![None; w.nodes.len()];
    let mut of: BTreeMap<Id, Id> = BTreeMap::new();
    for s in &w.steps {
        let own = s.element.filter(|e| matches!(valve_kind(m, *e), Some("zone_valve" | "master_valve")));
        let v = own.or_else(|| after.get(s.from).copied().flatten());
        if let Some(slot) = after.get_mut(s.to) {
            *slot = v;
        }
        if let (Some(e), Some(v)) = (s.element, v) {
            // A pipe is of the valve its water comes in after.
            of.entry(e).or_insert(v);
        }
    }
    of.extend(w.at.iter().filter_map(|(head, n)| Some((*head, after.get(*n).copied().flatten()?))));
    let masters = m.elements.keys().filter(|id| valve_kind(m, **id) == Some("master_valve")).copied();
    let named = masters.map(|id| (id, format!("{} {id}", m.language.word(msg!("Master Valve")))));
    let zones = w.zones.iter().map(|z| (z.valve, z.name.clone()));
    for (i, (valve, name)) in named.chain(zones).enumerate() {
        let colour = picked(i);
        // Two zones of one name are told apart by their valves.
        let twice = w.zones.iter().filter(|z| z.name == name).count() > 1;
        out.key.push((if twice { format!("{name} ({valve})") } else { name }, colour));
        out.of.insert(valve, colour);
        out.of.extend(of.iter().filter(|(_, v)| **v == valve).map(|(e, _)| (*e, colour)));
    }
    out
}

/// Each irrigation pipe with its nominal diameter, mm.
fn sizes(m: &Model) -> BTreeMap<Id, f64> {
    let of = |e: &Element| {
        let s = m.run_section(e.run()?, m.run_type(e)?);
        Some(s.dn.unwrap_or(s.width))
    };
    let pipes = m.elements.iter().filter(|(_, e)| e.category() == super::PIPE);
    pipes.filter_map(|(id, e)| Some((*id, of(e)?))).filter(|(_, d)| d.is_finite()).collect()
}

fn by_size(m: &Model) -> Colours {
    let sizes = sizes(m);
    // In tenths of a millimetre, which order and compare whole.
    let tenth = |d: f64| (d * 10.0).round() as i64;
    let each: Vec<i64> = sizes.values().map(|d| tenth(*d)).collect::<BTreeSet<_>>().into_iter().collect();
    let key = each.iter().enumerate().map(|(i, d)| (format!("DN {}", *d as f64 / 10.0), picked(i))).collect();
    let of = sizes.iter().filter_map(|(id, d)| Some((*id, picked(each.binary_search(&tenth(*d)).ok()?)))).collect();
    Colours { key, of }
}

fn by_flow(m: &Model, w: &Water) -> Colours {
    let flows: Vec<(Id, f64)> = w.lines.iter().map(|(id, l)| (*id, l.flow_l_min)).filter(|(_, q)| q.is_finite() && *q > 0.0).collect();
    let irrigation = |id: &Id| m.elements.get(*id).is_some_and(|e| e.category() == super::PIPE);
    let most = flows.iter().filter(|(id, _)| irrigation(id)).fold(0.0, |a: f64, (_, q)| a.max(*q));
    if most <= 0.0 {
        return Colours::default();
    }
    let step = most / BANDS as f64;
    let colour = |i: usize| {
        let c = crate::graphics::ramp(i as f64 / (BANDS - 1) as f64);
        // Darker than the ramp's own, which is made for a scan's points: yellow and cyan are lost on paper.
        [c.0, c.1, c.2].map(|x| (f64::from(x) * 0.8) as u8)
    };
    let round = |x: f64| (x * 10.0).round() / 10.0;
    let key = (0..BANDS).map(|i| (format!("{} – {} L/min", round(step * i as f64), round(step * (i + 1) as f64)), colour(i))).collect();
    let band = |q: f64| ((q / step - 1e-9).floor().max(0.0) as usize).min(BANDS - 1);
    Colours { key, of: flows.into_iter().filter(|(id, _)| irrigation(id)).map(|(id, q)| (id, colour(band(q)))).collect() }
}
