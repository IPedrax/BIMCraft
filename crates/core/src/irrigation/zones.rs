//! Which water goes where: sources, valves, zones, and what each pipe carries, worked out on the pipes' graph
//! ([`crate::routing::graph`]) and never stored.
//!
//! **Sources** are components with a pipe connector whose water flows out, of the irrigation or the cold water domain: a pump, a
//! mains tap. What one gives is its `Available Flow` and `Available Pressure`.
//!
//! **The way down** is walked from every source at once, each node by its shortest way, so a loop is taken from its near side.
//! A valve lets water through from its inlet to its outlet alone. A zone is what is fed through a zone valve, up to the next
//! one; a master valve's are the zone valves after it. Zone valves standing in a valve box take their water from the box's
//! inlet, its manifold. What no source reaches is walked from its valves, so a zone drawn before its source has its heads.
//!
//! **What a pipe carries.** In a zone, the flow of all the heads and drip lines after it. Before the valves, that of the greatest
//! zone after it, since zones water one at a time, and of any heads with no valve.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap, HashMap};
use std::sync::Arc;

use super::head::Head;
use crate::family::{Category, Domain, Family, Flow};
use crate::geom;
use crate::geom::P2;
use crate::model::{Component, Element, Id, Model};
use crate::routing::Carrier;
use crate::routing::graph::{self, Joint, Network};

/// A source's instance or type parameters: what it gives, L/min, and at what pressure, kPa.
pub const FLOW: &str = "Available Flow";
pub const SUPPLY: &str = "Available Pressure";
/// How far a pipe's end may lie from what it joins, mm: a valve stands level on sloping ground, so the ends of the pipe it parts
/// lie a little over and under its own.
pub const REACH: f64 = 20.0;
/// A zone valve's instance parameter, its zone's name; a valve box's, how many valves it holds.
pub const ZONE: &str = "Zone";
pub const CAPACITY: &str = "Valves";

#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    pub id: Id,
    pub flow_l_min: Option<f64>,
    pub pressure_kpa: Option<f64>,
}

/// What a zone valve feeds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Zone {
    pub valve: Id,
    pub name: String,
    pub master: Option<Id>,
    pub valve_box: Option<Id>,
    pub source: Option<Id>,
    pub heads: Vec<Id>,
    pub drip: Vec<Id>,
    pub drip_m: f64,
    pub flow_l_min: f64,
}

/// What a pipe carries, at the end its water comes in.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Line {
    pub zone: Option<Id>,
    pub source: Option<Id>,
    pub sprinklers: usize,
    pub flow_l_min: f64,
}

/// One step of the water's way: from node `from` to node `to` through `element`, none from a box's inlet to its valve's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    pub from: usize,
    pub to: usize,
    pub element: Option<Id>,
    pub length: Option<f64>,
    pub flow_l_min: f64,
}

/// The irrigation of a model.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Water {
    pub sources: Vec<Source>,
    /// By name, then by valve.
    pub zones: Vec<Zone>,
    pub lines: BTreeMap<Id, Line>,
    /// Each sprinkler with the zone valve that feeds it, for those water reaches.
    pub heads: BTreeMap<Id, Option<Id>>,
    /// The sprinklers no source and no valve reaches.
    pub unconnected: Vec<Id>,
    /// The valve boxes, each with the zone valves standing in it.
    pub boxes: BTreeMap<Id, Vec<Id>>,
    /// The pipes that join two zones after their valves.
    pub joining: Vec<Id>,
    /// Valves water reaches by their outlets.
    pub backwards: Vec<Id>,
    /// The ways taken, each after the one that brings its water; each sprinkler's node; each node's place.
    pub steps: Vec<Step>,
    pub at: BTreeMap<Id, usize>,
    pub nodes: Vec<[f64; 3]>,
    /// The source whose water each node has.
    pub fed: Vec<Option<Id>>,
}

/// A valve of the irrigation: its kind, and its connectors' places in its family's list by the way water goes.
struct Valve {
    kind: String,
    inlets: Vec<usize>,
    outlets: Vec<usize>,
}

fn component(m: &Model, id: Id) -> Option<(&Component, &crate::family::Family)> {
    let Element::Component(c) = m.elements.get(id)? else { return None };
    Some((c, m.families.get(&c.family)?))
}

/// The kind of irrigation valve component `id` is.
pub fn valve_kind(m: &Model, id: Id) -> Option<&str> {
    let (_, f) = component(m, id)?;
    f.kind.as_deref().filter(|_| f.category == Category::IrrigationValve)
}

/// What valve `id` is called: its zone's name, else `Zone` and its id.
pub fn zone_name(m: &Model, id: Id) -> String {
    let said = component(m, id).and_then(|(c, f)| m.component_values(f, c).ok()).and_then(|mut v| v.remove(ZONE));
    match said {
        Some(crate::family::Val::Text(s)) if !s.trim().is_empty() => s.trim().to_string(),
        _ => format!("Zone {id}"),
    }
}

/// Whether family `f` is a source of water: a pipe connector of it gives irrigation or cold water, and it is no valve and no
/// fitting water only goes through.
pub fn is_source(f: &Family) -> bool {
    let gives = f.connectors.iter().any(|k| {
        k.kind.carrier() == Some(Carrier::Pipe) && k.flow == Flow::Out && matches!(k.domain, Some(Domain::Irrigation | Domain::Cold))
    });
    gives && f.category != Category::IrrigationValve && !(f.category.fitting_of().is_some() && f.connectors.len() > 1)
}

/// Whether water goes through family `f`, in at one connector and out at another, so that on a pipe it parts it.
pub fn goes_through(f: &Family) -> bool {
    [Flow::In, Flow::Out].iter().all(|w| f.connectors.iter().any(|k| k.flow == *w))
}

/// Component `id` as a source ([`is_source`]).
pub fn source(m: &Model, id: Id) -> Option<Source> {
    let (c, f) = component(m, id)?;
    let x = |name: &str| crate::plants::generic::number(f, c, name).filter(|x| x.is_finite() && *x > 0.0);
    is_source(f).then(|| Source { id, flow_l_min: x(FLOW), pressure_kpa: x(SUPPLY) })
}

/// Whether point `p` is in valve box `c` in plan, by its outline: for one of a family without a length and a width.
fn inside(m: &Model, c: &Component, p: P2) -> bool {
    m.component_pieces(c).iter().any(|piece| geom::contains(&piece.outline, p))
}

/// The walk down from the sources: how far each node is, and the step that reached it.
struct Walk<'a> {
    net: &'a Network,
    /// Each node's edges.
    round: Vec<Vec<usize>>,
    /// The nodes of each valve's inlets and outlets.
    ways: HashMap<Id, (Vec<usize>, Vec<usize>)>,
    /// The nodes a box's inlet feeds: its valves' inlets.
    manifold: HashMap<usize, Vec<usize>>,
    reached: Vec<bool>,
    source: Vec<Option<Id>>,
    steps: Vec<Step>,
}

/// A place in the queue, nearest first, then by node so that ties fall one way: mm in whole microns.
type Next = Reverse<(u64, usize, Option<(usize, Option<usize>)>)>;

impl Walk<'_> {
    /// Every node water reaches from `seeds` that none has yet.
    fn from(&mut self, seeds: &[(usize, Option<Id>)]) {
        let mut queue: BinaryHeap<Next> = seeds.iter().map(|(n, _)| Reverse((0, *n, None))).collect();
        let given: HashMap<usize, Option<Id>> = seeds.iter().copied().collect();
        while let Some(Reverse((far, n, by))) = queue.pop() {
            if self.reached.get(n).copied().unwrap_or(true) {
                continue;
            }
            self.reached[n] = true;
            match by {
                Some((from, edge)) => {
                    self.source[n] = self.source[from];
                    let e = edge.and_then(|e| self.net.edges.get(e));
                    let (element, length) = (e.map(|e| e.element), e.and_then(|e| e.length));
                    self.steps.push(Step { from, to: n, element, length, flow_l_min: 0.0 });
                }
                None => self.source[n] = given.get(&n).copied().flatten(),
            }
            for &i in &self.round[n] {
                let e = &self.net.edges[i];
                let to = if e.from == n { e.to } else { e.from };
                // A valve is gone through from its inlet to its outlet alone.
                if let Some((inlets, outlets)) = self.ways.get(&e.element)
                    && !(inlets.contains(&n) && outlets.contains(&to))
                {
                    continue;
                }
                if !self.reached[to] {
                    let step = (e.length.unwrap_or(0.0).max(0.0) * 1000.0) as u64 + 1;
                    queue.push(Reverse((far.saturating_add(step), to, Some((n, Some(i))))));
                }
            }
            for &to in self.manifold.get(&n).into_iter().flatten() {
                if !self.reached[to] {
                    queue.push(Reverse((far.saturating_add(1), to, Some((n, None)))));
                }
            }
        }
    }
}

/// What water passes a node on its way: heads, their flow outside any zone, and the greatest zone's after it.
#[derive(Clone, Copy, Default)]
struct Load {
    heads: usize,
    open: f64,
    zone: f64,
}

/// The irrigation of `m`, worked out whole.
fn work_out(m: &Model) -> Result<Water, String> {
    let net = graph::graph(m, Carrier::Pipe, None, None, REACH)?;
    let mut out = Water { nodes: net.nodes.iter().map(|n| n.at).collect(), ..Water::default() };
    let mut heads: BTreeMap<Id, f64> = BTreeMap::new();
    let mut valves: BTreeMap<Id, Valve> = BTreeMap::new();
    for (id, e) in m.elements.iter() {
        let Element::Component(c) = e else { continue };
        let Some(f) = m.families.get(&c.family) else { continue };
        if let Some(h) = Head::of(f, c) {
            heads.insert(*id, h.flow_l_min().unwrap_or(0.0));
        } else if let Some(kind) = f.kind.clone().filter(|_| f.category == Category::IrrigationValve) {
            let of = |w: Flow| f.connectors.iter().enumerate().filter(|(_, k)| k.flow == w).map(|(i, _)| i).collect::<Vec<_>>();
            valves.insert(*id, Valve { kind, inlets: of(Flow::In), outlets: of(Flow::Out) });
        } else if let Some(s) = source(m, *id) {
            out.sources.push(s);
        }
    }
    // Where each component's connectors are among the nodes, and each node's edges.
    let mut places: HashMap<Id, Vec<(usize, usize)>> = HashMap::new();
    for (n, node) in net.nodes.iter().enumerate() {
        for j in &node.joints {
            if let Joint::Connector { element, index, .. } = j {
                places.entry(*element).or_default().push((*index, n));
            }
        }
    }
    let mut round: Vec<Vec<usize>> = vec![Vec::new(); net.nodes.len()];
    for (i, e) in net.edges.iter().enumerate() {
        round[e.from].push(i);
        if e.to != e.from {
            round[e.to].push(i);
        }
    }
    let nodes = |id: Id, which: &[usize]| -> Vec<usize> {
        places.get(&id).into_iter().flatten().filter(|(i, _)| which.contains(i)).map(|(_, n)| *n).collect()
    };
    let ways: HashMap<Id, (Vec<usize>, Vec<usize>)> = valves
        .iter()
        .filter(|(_, v)| !v.inlets.is_empty() && !v.outlets.is_empty())
        .map(|(id, v)| (*id, (nodes(*id, &v.inlets), nodes(*id, &v.outlets))))
        .collect();
    // The zone valves standing in each box, and the inlets of those with no pipe of their own: the box's inlet feeds them.
    let mut manifold: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut boxed: BTreeMap<Id, Id> = BTreeMap::new();
    for (id, _) in valves.iter().filter(|(_, v)| v.kind == "valve_box") {
        let Some((c, _)) = component(m, *id) else { continue };
        let mut mine = Vec::new();
        for (v, _) in valves.iter().filter(|(v, k)| k.kind == "zone_valve" && !boxed.contains_key(v)) {
            if component(m, *v).is_some_and(|(vc, _)| inside(m, c, vc.at)) {
                mine.push(*v);
            }
        }
        // One of a family that gives its size says which are its valves.
        if super::boxes::Frame::at(m, *id, 0).is_some() {
            mine = super::boxes::valves_in(m, *id);
        }
        for v in &mine {
            boxed.insert(*v, *id);
        }
        for &(_, n) in places.get(id).into_iter().flatten() {
            let bare = |v: &Id| ways.get(v).map(|(i, _)| i.clone()).unwrap_or_default();
            let open = |i: &usize| net.nodes.get(*i).is_some_and(|x| x.joints.len() == 1);
            manifold.entry(n).or_default().extend(mine.iter().flat_map(bare).filter(open));
        }
        out.boxes.insert(*id, mine);
    }
    let count = net.nodes.len();
    let mut walk = Walk { net: &net, round, ways, manifold, reached: vec![false; count], source: vec![None; count], steps: Vec::new() };
    let seeds: Vec<(usize, Option<Id>)> =
        out.sources.iter().flat_map(|s| places.get(&s.id).into_iter().flatten().map(|(_, n)| (*n, Some(s.id)))).collect();
    walk.from(&seeds);
    // What no source reaches, from its valves: masters first, then boxes, then the rest, so each is walked from its head.
    for kinds in [&["master_valve"][..], &["valve_box"], &["backflow", "zone_valve"]] {
        for (id, v) in valves.iter().filter(|(_, v)| kinds.contains(&v.kind.as_str())) {
            let first =
                if v.inlets.is_empty() { places.get(id).into_iter().flatten().map(|(_, n)| *n).collect() } else { nodes(*id, &v.inlets) };
            // Reached by its outlet: water comes the wrong way.
            let after = nodes(*id, &v.outlets);
            if first.iter().all(|n| !walk.reached[*n]) && after.iter().any(|n| walk.reached[*n]) {
                out.backwards.push(*id);
            }
            walk.from(&first.into_iter().map(|n| (n, None)).collect::<Vec<_>>());
        }
    }
    let Walk { reached, source, mut steps, .. } = walk;
    // Down: the zone and the master each node is after.
    let (mut zone, mut master): (Vec<Option<Id>>, Vec<Option<Id>>) = (vec![None; count], vec![None; count]);
    for s in &steps {
        let kind = s.element.and_then(|e| valves.get(&e)).map(|v| v.kind.as_str());
        zone[s.to] = if kind == Some("zone_valve") { s.element } else { zone[s.from] };
        master[s.to] = if kind == Some("master_valve") { s.element } else { master[s.from] };
    }
    let mut zones: BTreeMap<Id, Zone> = valves
        .iter()
        .filter(|(_, v)| v.kind == "zone_valve")
        .map(|(id, _)| (*id, Zone { valve: *id, name: zone_name(m, *id), valve_box: boxed.get(id).copied(), ..Zone::default() }))
        .collect();
    for (id, z) in &mut zones {
        if let Some(n) = nodes(*id, &valves[id].inlets).into_iter().find(|n| reached[*n]) {
            (z.master, z.source) = (master[n], source[n]);
        }
    }
    let mut load: Vec<Load> = vec![Load::default(); count];
    for (id, flow) in &heads {
        let Some(n) = places.get(id).and_then(|p| p.iter().map(|(_, n)| *n).find(|n| reached[*n])) else {
            out.unconnected.push(*id);
            continue;
        };
        load[n].heads += 1;
        load[n].open += flow;
        out.heads.insert(*id, zone[n]);
        out.at.insert(*id, n);
        if let Some(z) = zone[n].and_then(|z| zones.get_mut(&z)) {
            z.heads.push(*id);
        }
    }
    // A drip line's water, a share to each piece of it by its length, drawn where the piece ends.
    let mut whole: HashMap<Id, f64> = HashMap::new();
    for e in &net.edges {
        *whole.entry(e.element).or_default() += e.length.unwrap_or(0.0);
    }
    let taken: BTreeSet<(usize, usize, Id)> = steps.iter().filter_map(|s| Some((s.from.min(s.to), s.from.max(s.to), s.element?))).collect();
    let mut drips: BTreeMap<Id, Option<f64>> = BTreeMap::new();
    let mut end = vec![0usize; count];
    for (i, s) in steps.iter().enumerate() {
        end[s.to] = i + 1;
    }
    for e in &net.edges {
        if !reached[e.from] || !reached[e.to] {
            continue;
        }
        let far = if end[e.to] >= end[e.from] { e.to } else { e.from };
        if let Some(q) = *drips.entry(e.element).or_insert_with(|| super::drip::flow_l_min(m, e.element)) {
            let share = e.length.unwrap_or(0.0) / whole.get(&e.element).copied().unwrap_or(0.0).max(1e-9);
            load[far].open += q * share;
            if let Some(z) = zone[far].and_then(|z| zones.get_mut(&z)) {
                z.drip_m += crate::routing::fitting::cut_length(m, e.element).unwrap_or(0.0) * share / 1000.0;
                if !z.drip.contains(&e.element) {
                    z.drip.push(e.element);
                }
            }
        }
        // A way not taken between two zones joins them after their valves.
        let pipe = e.length.is_some();
        let through = valves.contains_key(&e.element);
        if pipe && !through && zone[e.from] != zone[e.to] && !taken.contains(&(e.from.min(e.to), e.from.max(e.to), e.element)) {
            out.joining.push(e.element);
        }
    }
    // Up: each step hands what passes it to the node before it.
    for s in steps.iter_mut().rev() {
        let l = load[s.to];
        s.flow_l_min = l.open + l.zone;
        let passes = s.element.and_then(|e| zones.get_mut(&e));
        let up = &mut load[s.from];
        up.heads += l.heads;
        if let Some(z) = passes {
            z.flow_l_min = s.flow_l_min;
            up.zone = up.zone.max(s.flow_l_min);
        } else {
            up.open += l.open;
            up.zone = up.zone.max(l.zone);
        }
        if let Some(id) = s.element.filter(|id| m.elements.get(*id).is_some_and(|e| e.run().is_some())) {
            let line = out.lines.entry(id).or_insert(Line { zone: zone[s.to], source: source[s.to], ..Line::default() });
            line.sprinklers = line.sprinklers.max(l.heads);
            line.flow_l_min = line.flow_l_min.max(s.flow_l_min);
        }
    }
    out.joining.sort_unstable();
    out.joining.dedup();
    out.zones = zones.into_values().collect();
    out.zones.sort_by(|a, b| natural(&a.name).cmp(&natural(&b.name)).then(a.valve.cmp(&b.valve)));
    out.steps = steps;
    out.fed = source;
    Ok(out)
}

/// What the irrigation says of element `id`, for `element_json`: a pipe's `sprinklers`, `flow_l_min` and `zone`; a sprinkler's
/// `zone`; a zone valve's `zone`, `sprinklers`, `flow_l_min`, `master` and `box`. None for anything else.
pub fn described(m: &Model, id: Id, e: &Element) -> Option<serde_json::Map<String, serde_json::Value>> {
    use serde_json::json;
    let kind = match e {
        Element::IrrigationPipe(_) => "pipe",
        Element::Component(c) => match m.families.get(&c.family)?.category {
            Category::IrrigationSprinkler => "head",
            Category::IrrigationValve => "valve",
            _ => return None,
        },
        _ => return None,
    };
    let w = m.irrigation().ok()?;
    let name = |v: Option<Id>| v.and_then(|v| w.zone(v)).map(|z| z.name.clone());
    let round = |x: f64| (x * 1000.0).round() / 1000.0;
    let mut out = serde_json::Map::new();
    match kind {
        "pipe" => {
            let l = w.lines.get(&id).copied().unwrap_or_default();
            out.insert("zone".into(), json!(name(l.zone)));
            out.insert("sprinklers".into(), json!(l.sprinklers));
            // One no water reaches still gives what its emitters do.
            if w.lines.contains_key(&id) {
                out.insert("flow_l_min".into(), json!(round(l.flow_l_min)));
            }
        }
        "head" => {
            out.insert("zone".into(), json!(name(w.heads.get(&id).copied().flatten())));
        }
        _ => {
            let z = w.zone(id)?;
            out.insert("zone".into(), json!(z.name));
            out.insert("sprinklers".into(), json!(z.heads.len()));
            out.insert("flow_l_min".into(), json!(round(z.flow_l_min)));
            out.insert("master".into(), json!(z.master));
            out.insert("box".into(), json!(z.valve_box));
        }
    }
    Some(out)
}

/// Whether each node of `w` is after a master valve.
pub fn after_masters(m: &Model, w: &Water) -> Vec<bool> {
    let mut out = vec![false; w.nodes.len()];
    for s in &w.steps {
        out[s.to] = out[s.from] || s.element.and_then(|e| valve_kind(m, e)) == Some("master_valve");
    }
    out
}

/// A name as people sort it: its numbers by their value, `Zone 2` before `Zone 10`.
fn natural(s: &str) -> Vec<(u64, String)> {
    let mut out: Vec<(u64, String)> = Vec::new();
    let mut digits = String::new();
    for ch in s.chars().chain(std::iter::once('\0')) {
        if ch.is_ascii_digit() && digits.len() < 18 {
            digits.push(ch);
            continue;
        }
        if !digits.is_empty() {
            out.push((digits.parse().unwrap_or(0), String::new()));
            digits.clear();
        }
        match out.last_mut() {
            Some((0, text)) if !text.is_empty() => text.extend(ch.to_lowercase()),
            _ => out.push((0, ch.to_lowercase().collect())),
        }
    }
    out
}

impl Water {
    pub fn zone(&self, valve: Id) -> Option<&Zone> {
        self.zones.iter().find(|z| z.valve == valve)
    }

    /// The zone valves after master valve `id`.
    pub fn after(&self, id: Id) -> impl Iterator<Item = &Zone> {
        self.zones.iter().filter(move |z| z.master == Some(id))
    }
}

impl Model {
    /// The irrigation of the project ([`Water`]), kept until its elements, types, codes or families change. An error where the
    /// pipes are too many for one graph.
    pub fn irrigation(&self) -> Result<Arc<Water>, String> {
        self.derived.irrigation(&self.elements, (&self.types, &self.codes, &self.families), || work_out(self))
    }
}
