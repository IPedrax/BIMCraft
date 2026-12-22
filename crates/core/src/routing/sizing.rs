//! Sizing on the model (R-7, #169 step 5): `water_size`, `drain_size`, `vent_size` and `storm_size` given a `system` walk
//! that system's pipes as a tree from where it starts (its source, its outlet, its vent's open end) and size every pipe by
//! what lies beyond it: the fixtures' weights, flows and units (the plumbing code's Fixtures, by each fixture family's
//! `kind`), the roof drains' rain. Velocity and friction use the inside diameter of the pipe's segment; cold water's
//! fittings' equivalent lengths are those of the fittings the solver placed along the path to the farthest fixture, by
//! part and angle. `apply` sets each pipe's size, and the solver's step after the command resizes its fittings.
//!
//! The tree is the routing graph ([`super::graph`]) of the system's pipes, through the fittings and accessories placed by
//! hand; the solver's own fittings are left out of it (they stand on their runs, whose lines already meet), and counted
//! where the path turns through them. A loop is reported and walked as a tree from the start.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde_json::{Value, json};

use super::Carrier;
use super::graph::{self, Joint, Network};
use super::preference::Size;
use crate::family::Category;
use crate::ids::Guid;
use crate::model::{Element, Id, Model};

/// The most pipes one system sized at once holds.
pub const MAX_PIPES: usize = 20_000;

/// Which open end a tree starts from when none is named: a drain's lowest, a water system's or a vent's highest.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Start {
    Lowest,
    Highest,
}

/// A fixture at a node: its component, its family's kind and category.
#[derive(Clone, Debug)]
pub struct Fixture {
    pub id: Id,
    pub kind: String,
    pub category: Category,
}

/// A system's pipes as a tree from its start.
pub struct Tree {
    pub net: Network,
    /// The nodes in the order they were reached, the start first.
    pub order: Vec<usize>,
    /// Each node's edge toward the start (none: the start, or a node not reached).
    pub parent: Vec<Option<usize>>,
    pub root: usize,
    /// How far each node is from the start along the pipes, mm.
    pub reach: Vec<f64>,
    /// The fixtures at each node reached, each once.
    pub fixtures: BTreeMap<usize, Vec<Fixture>>,
    pub warnings: Vec<String>,
}

impl Tree {
    /// The node an edge leads away from the start to.
    pub fn far(&self, e: usize) -> usize {
        let edge = &self.net.edges[e];
        if self.parent[edge.to] == Some(e) { edge.to } else { edge.from }
    }

    /// The node an edge comes from, toward the start.
    pub fn near(&self, e: usize) -> usize {
        let edge = &self.net.edges[e];
        if self.parent[edge.to] == Some(e) { edge.from } else { edge.to }
    }

    /// The tree's pipes, each once, in the order they were reached.
    pub fn runs(&self) -> Vec<Id> {
        let mut seen = BTreeSet::new();
        self.order.iter().filter_map(|n| self.parent[*n]).map(|e| self.net.edges[e].element).filter(|id| seen.insert(*id)).collect()
    }

    /// The edges of the tree, the deepest first: what each node's load is summed in.
    pub fn edges_outward_last(&self) -> Vec<usize> {
        self.order.iter().rev().filter_map(|n| self.parent[*n]).collect()
    }
}

fn is_auto_fitting(m: &Model, id: Id) -> bool {
    matches!(m.elements.get(id), Some(Element::Component(c)) if c.fitting.as_ref().is_some_and(|f| f.auto))
}

fn system_of(m: &Model, id: Id) -> Option<&str> {
    let e = m.elements.get(id)?;
    e.run().map(|r| m.run_system(e.category(), r))
}

/// The fixture a joint is, if it is one: a component of a fixture's or a drain's category, not a fitting.
fn fixture_of(m: &Model, j: &Joint) -> Option<Fixture> {
    let Joint::Connector { element, .. } = j else { return None };
    let Some(Element::Component(c)) = m.elements.get(*element) else { return None };
    if c.fitting.is_some() {
        return None;
    }
    let f = m.families.get(&c.family)?;
    if !matches!(f.category, Category::Plumbing | Category::Drain) {
        return None;
    }
    Some(Fixture { id: *element, kind: f.kind.clone().unwrap_or_default(), category: f.category })
}

/// The pipe network of the model, every system's, for the trees of one or two systems.
pub fn network(m: &Model) -> Result<Network, String> {
    graph::graph(m, Carrier::Pipe, None, None, graph::TOLERANCE)
}

/// Whether edge `e` of `net` is in system `system`'s tree: a pipe of it, or a fitting or an accessory placed by hand.
fn carries(m: &Model, net: &Network, e: usize, system: &str) -> bool {
    let id = net.edges[e].element;
    match net.edges[e].length {
        Some(_) => system_of(m, id) == Some(system),
        None => !is_auto_fitting(m, id),
    }
}

/// The tree of `system`'s pipes in `net`, from node `from` (none: its open end, lowest or highest as `start` says, that
/// no fixture stands at).
pub fn tree(m: &Model, net: Network, system: &str, from: Option<usize>, start: Start) -> Result<Tree, String> {
    let mut by_node: Vec<Vec<usize>> = vec![Vec::new(); net.nodes.len()];
    let mut pipes = BTreeSet::new();
    for (i, e) in net.edges.iter().enumerate() {
        if carries(m, &net, i, system) {
            by_node[e.from].push(i);
            if e.to != e.from {
                by_node[e.to].push(i);
            }
            if e.length.is_some() {
                pipes.insert(e.element);
            }
        }
    }
    if pipes.is_empty() {
        return Err(format!("no pipe belongs to system `{system}`: give its pipes that `system`, or name another"));
    }
    if pipes.len() > MAX_PIPES {
        return Err(format!("system `{system}` has {} pipes; up to {MAX_PIPES} are sized at once", pipes.len()));
    }
    let root = match from {
        Some(n) => n,
        None => {
            // Its open ends: a pipe's end that meets nothing of the system, and no fixture.
            let open: Vec<usize> = (0..net.nodes.len())
                .filter(|&n| by_node[n].len() == 1 && net.edges[by_node[n][0]].length.is_some())
                .filter(|&n| net.nodes[n].joints.iter().all(|j| fixture_of(m, j).is_none()))
                .filter(|&n| net.nodes[n].joints.iter().filter(|j| matches!(j, Joint::RunEnd { .. })).count() == 1)
                .collect();
            let z = |n: &usize| net.nodes[*n].at[2];
            let pick = match start {
                Start::Lowest => open.iter().min_by(|a, b| z(a).total_cmp(&z(b)).then(a.cmp(b))),
                Start::Highest => open.iter().max_by(|a, b| z(a).total_cmp(&z(b)).then(b.cmp(a))),
            };
            *pick.ok_or_else(|| format!("system `{system}` has no open end to start from: name its start with `from`"))?
        }
    };
    let n = net.nodes.len();
    let mut parent = vec![None; n];
    let mut reach = vec![0.0; n];
    let mut seen = vec![false; n];
    let mut order = Vec::new();
    let mut warnings = Vec::new();
    let mut queue = VecDeque::from([root]);
    seen[root] = true;
    let mut loops = 0usize;
    while let Some(at) = queue.pop_front() {
        order.push(at);
        for &e in &by_node[at] {
            if parent[at] == Some(e) {
                continue;
            }
            let edge = &net.edges[e];
            let other = if edge.from == at { edge.to } else { edge.from };
            if seen[other] {
                // An edge back to what was reached: a loop, unless it is the way here.
                if parent[other] != Some(e) {
                    loops += 1;
                }
                continue;
            }
            seen[other] = true;
            parent[other] = Some(e);
            reach[other] = reach[at] + edge.length.unwrap_or(0.0);
            queue.push_back(other);
        }
    }
    if loops > 0 {
        warnings
            .push(format!("system `{system}` loops ({loops} times): it is sized as a tree from its start, each loop cut where it closes"));
    }
    let unreached: BTreeSet<Id> =
        pipes.iter().copied().filter(|id| !order.iter().any(|n| parent[*n].is_some_and(|e| net.edges[e].element == *id))).collect();
    if !unreached.is_empty() && order.len() > 1 {
        let ids: Vec<String> = unreached.iter().take(20).map(|i| i.to_string()).collect();
        warnings.push(format!("pipes of system `{system}` not joined to its start are left out: {}", ids.join(", ")));
    }
    let mut fixtures: BTreeMap<usize, Vec<Fixture>> = BTreeMap::new();
    let mut counted = BTreeSet::new();
    for &node in &order {
        for j in &net.nodes[node].joints {
            if let Some(f) = fixture_of(m, j)
                && counted.insert(f.id)
            {
                fixtures.entry(node).or_default().push(f);
            }
        }
    }
    Ok(Tree { net, order, parent, root, reach, fixtures, warnings })
}

/// The node a `from` names: a pipe's open end (its end that meets no other pipe of the system, else its start), or a
/// component's connector of a pipe (the first in the tree's network).
pub fn node_of(m: &Model, net: &Network, from: Id, system: &str) -> Result<usize, String> {
    let e = m.elements.get(from).ok_or_else(|| format!("`from`: no element {from}"))?;
    let nodes_with =
        |pred: &dyn Fn(&Joint) -> bool| -> Vec<usize> { (0..net.nodes.len()).filter(|&n| net.nodes[n].joints.iter().any(pred)).collect() };
    if e.run().is_some() {
        let ends = nodes_with(&|j| matches!(j, Joint::RunEnd { run, .. } if *run == from));
        let lonely = ends.iter().copied().find(|&n| {
            net.nodes[n].joints.iter().filter(|j| matches!(j, Joint::RunEnd { run, .. } if system_of(m, *run) == Some(system))).count() == 1
        });
        return lonely.or_else(|| ends.first().copied()).ok_or_else(|| format!("`from`: pipe {from} has no ends in the network"));
    }
    nodes_with(&|j| matches!(j, Joint::Connector { element, .. } if *element == from))
        .first()
        .copied()
        .ok_or_else(|| format!("`from`: {from} is no pipe and has no pipe connector"))
}

/// The sizes a pipe may take, smallest first: nominal size and inside diameter, from its type's routing preference's
/// segments (each in its range), and whether they are its own (false: from `fallback`, a type without a preference).
pub fn sizes_for(m: &Model, id: Id, fallback: Option<&super::Segment>) -> (Vec<(f64, f64, f64)>, bool) {
    let Some(e) = m.elements.get(id) else { return (Vec::new(), false) };
    if let Some(p) = m.run_type(e).and_then(|t| t.routing.as_ref()) {
        let segments = m.segments(p.carrier);
        let mut out: Vec<(f64, f64, f64)> = p
            .segments
            .iter()
            .filter_map(|r| segments.get(&r.segment).map(|s| (r, s)))
            .flat_map(|(r, s)| s.sizes.iter().filter(|z| r.holds(z.dn)).map(|z| (z.dn, z.inner, z.outer)).collect::<Vec<_>>())
            .collect();
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        out.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-9);
        return (out, true);
    }
    (fallback.map(|s| s.sizes.iter().map(|z| (z.dn, z.inner, z.outer)).collect()).unwrap_or_default(), false)
}

/// The roughness of a pipe's segment, mm: its own, else `fallback`'s.
fn roughness_of(m: &Model, id: Id, dn: f64, fallback: &super::Segment) -> f64 {
    let Some(e) = m.elements.get(id) else { return fallback.roughness_mm };
    let Some(p) = m.run_type(e).and_then(|t| t.routing.as_ref()) else { return fallback.roughness_mm };
    let segments = m.segments(p.carrier);
    p.segment_for(&segments, dn).map_or(fallback.roughness_mm, |(_, s)| s.roughness_mm)
}

/// The segment a pipe's size `dn` is in: its own, else `fallback`.
fn segment_of(m: &Model, id: Id, dn: f64, fallback: &super::Segment) -> super::Segment {
    let Some(e) = m.elements.get(id) else { return fallback.clone() };
    let Some(p) = m.run_type(e).and_then(|t| t.routing.as_ref()) else { return fallback.clone() };
    let segments = m.segments(p.carrier);
    p.segment_for(&segments, dn).map_or_else(|| fallback.clone(), |(_, s)| s.clone())
}

/// A pipe's size found: what `apply` sets, and whether it can.
#[derive(Clone, Debug)]
pub struct Found {
    pub id: Id,
    pub dn: Option<f64>,
    pub reply: serde_json::Map<String, Value>,
    /// Why `apply` can't set it, if it can't.
    pub not: Option<String>,
}

/// Sets each found size on its pipe, where its type's preference lists it: what was set, and what wasn't and why.
pub fn apply(m: &mut Model, found: &[Found]) -> (Vec<Id>, Vec<Value>) {
    let mut set = Vec::new();
    let mut not = Vec::new();
    for f in found {
        if let Some(why) = &f.not {
            not.push(json!({"id": f.id, "why": why}));
            continue;
        }
        let Some(dn) = f.dn else { continue };
        let Some(e) = m.elements.get(f.id) else { continue };
        let (Some(r), Some(t)) = (e.run(), m.run_type(e)) else { continue };
        let size = Size::Round { dn };
        if let Err(why) = super::preference::check_size(m, e.category(), &r.type_name, t, &size) {
            not.push(json!({"id": f.id, "why": why}));
            continue;
        }
        if r.size == Some(size) {
            continue;
        }
        if let Some(r) = m.elements.get_mut(f.id).and_then(Element::run_mut) {
            r.size = Some(size);
            r.imported = None;
            set.push(f.id);
        }
    }
    (set, not)
}

/// What lies beyond an edge, summed: fixtures by kind, roof drains, and the largest of their drains.
#[derive(Clone, Debug, Default)]
pub struct Load {
    pub kinds: BTreeMap<String, f64>,
    pub drains: f64,
    pub fixture_dn: f64,
    pub wc: bool,
    /// The largest size found beyond it.
    pub below_dn: f64,
    /// A stack stands beyond it.
    pub stack: bool,
}

impl Load {
    fn add(&mut self, o: &Load) {
        for (k, n) in &o.kinds {
            *self.kinds.entry(k.clone()).or_default() += n;
        }
        self.drains += o.drains;
        self.fixture_dn = self.fixture_dn.max(o.fixture_dn);
        self.below_dn = self.below_dn.max(o.below_dn);
        self.wc |= o.wc;
        self.stack |= o.stack;
    }

    fn list(&self) -> Vec<(&str, f64)> {
        self.kinds.iter().map(|(k, n)| (k.as_str(), *n)).collect()
    }
}

/// Each node's own load: its fixtures, those the library knows, counted; the unknown named in `warnings`.
fn own_loads(m: &Model, t: &Tree, warnings: &mut Vec<String>) -> Vec<Load> {
    let library = m.rules::<crate::plumbing::Fixtures>();
    let mut loads = vec![Load::default(); t.net.nodes.len()];
    let mut unknown = BTreeSet::new();
    for (node, list) in &t.fixtures {
        for f in list {
            if f.category == Category::Drain {
                loads[*node].drains += 1.0;
                continue;
            }
            match library.fixture(&f.kind) {
                Some(row) => {
                    *loads[*node].kinds.entry(f.kind.clone()).or_default() += 1.0;
                    loads[*node].fixture_dn = loads[*node].fixture_dn.max(row.drain_dn);
                    loads[*node].wc |= f.kind == "wc";
                }
                None => {
                    unknown.insert(f.id);
                }
            }
        }
    }
    if !unknown.is_empty() {
        let ids: Vec<String> = unknown.iter().map(|i| i.to_string()).collect();
        warnings.push(format!(
            "fixtures whose family's kind the plumbing code's Fixtures don't list are left out: {} (give each family a kind: {})",
            ids.join(", "),
            library.kinds().join(", ")
        ));
    }
    loads
}

/// The load beyond each edge (by edge), summed from the far ends in.
fn edge_loads(t: &Tree, own: &[Load], stack: &dyn Fn(usize) -> bool) -> BTreeMap<usize, Load> {
    let mut node_load: Vec<Load> = own.to_vec();
    let mut out = BTreeMap::new();
    for e in t.edges_outward_last() {
        let (far, near) = (t.far(e), t.near(e));
        let mut l = node_load[far].clone();
        l.stack |= stack(e);
        out.insert(e, l.clone());
        node_load[near].add(&l);
    }
    out
}

/// The edges of each pipe in the tree, nearest the start first.
fn run_edges(t: &Tree) -> BTreeMap<Id, Vec<usize>> {
    let mut out: BTreeMap<Id, Vec<usize>> = BTreeMap::new();
    for &n in &t.order {
        if let Some(e) = t.parent[n] {
            out.entry(t.net.edges[e].element).or_default().push(e);
        }
    }
    out
}

fn round(x: f64, k: f64) -> f64 {
    (x * k).round() / k + 0.0
}

/// Cold water on a system: each pipe's design flow from the fixtures beyond it, the smallest size of its segment that
/// keeps the speed, and the pressure left at the farthest fixture with the fittings placed along the way.
pub struct Water<'a> {
    pub method: crate::water::Method,
    pub pressure: Option<f64>,
    pub rules: &'a crate::water::WaterRules,
    pub fallback: &'a super::Segment,
}

impl Water<'_> {
    pub fn size(&self, m: &Model, t: &Tree) -> (Vec<Found>, Value, Vec<String>) {
        let library = m.rules::<crate::plumbing::Fixtures>();
        let mut warnings = t.warnings.clone();
        let own = own_loads(m, t, &mut warnings);
        let loads = edge_loads(t, &own, &|_| false);
        let flow_of = |e: usize| loads.get(&e).map_or(0.0, |l| self.rules.design_flow(self.method, &l.list(), &library));
        let mut found = Vec::new();
        let mut dn_of: BTreeMap<Id, (f64, f64)> = BTreeMap::new();
        for (id, edges) in run_edges(t) {
            let q = edges.iter().map(|e| flow_of(*e)).fold(0.0, f64::max);
            let (sizes, own) = sizes_for(m, id, Some(self.fallback));
            let mut reply = serde_json::Map::new();
            reply.insert("id".into(), json!(id));
            reply.insert("flow_lps".into(), json!(round(q, 1000.0)));
            if q <= 0.0 {
                reply.insert("note".into(), json!("no fixture beyond it"));
                found.push(Found { id, dn: None, reply, not: None });
                continue;
            }
            let pick = sizes.iter().find(|(dn, inner, _)| {
                crate::water::head_loss(q, *inner, roughness_of(m, id, *dn, self.fallback)).0 <= self.rules.max_speed + 1e-9
            });
            let Some(&(dn, inner, _)) = pick else {
                warnings.push(format!("pipe {id}: no size of its segment keeps {q:.3} L/s within {} m/s", self.rules.max_speed));
                found.push(Found { id, dn: None, reply, not: None });
                continue;
            };
            let speed = crate::water::head_loss(q, inner, roughness_of(m, id, dn, self.fallback)).0;
            reply.insert("dn".into(), json!(dn));
            reply.insert("inside_mm".into(), json!(round(inner, 10.0)));
            reply.insert("speed_ms".into(), json!(round(speed, 100.0)));
            dn_of.insert(id, (dn, inner));
            let not = (!own).then(|| "its type has no routing preference: its size is its type's".to_string());
            found.push(Found { id, dn: Some(dn), reply, not });
        }
        // The farthest fixture, and the way to it.
        let far = t.fixtures.keys().copied().max_by(|a, b| t.reach[*a].total_cmp(&t.reach[*b]).then(b.cmp(a)));
        let critical = match far {
            None => Value::Null,
            Some(end) => {
                let path = path_to(t, end);
                let mut fittings: BTreeMap<String, f64> = BTreeMap::new();
                let (mut loss, mut length, mut equivalent) = (0.0, 0.0, 0.0);
                for (i, &e) in path.iter().enumerate() {
                    let id = t.net.edges[e].element;
                    let piece = t.net.edges[e].length.unwrap_or(0.0) / 1000.0;
                    let q = flow_of(e);
                    let Some(&(dn, inner)) = dn_of.get(&id) else { continue };
                    // The fitting where the way turns from this pipe onto the next, counted at this pipe's size.
                    let mut le = 0.0;
                    if let Some(&next) = path.get(i + 1)
                        && let Some(kind) = fitting_between(m, id, t.net.edges[next].element)
                    {
                        let seg = segment_of(m, id, dn, self.fallback);
                        match seg.equivalent_length(dn, &kind) {
                            Some(x) => {
                                le = x;
                                *fittings.entry(kind).or_default() += 1.0;
                            }
                            None => warnings
                                .push(format!("pipe {id}'s segment has no equivalent length of `{kind}` in DN {dn}: counted as none")),
                        }
                    }
                    let (_, j) = crate::water::head_loss(q, inner, roughness_of(m, id, dn, self.fallback));
                    loss += j * (piece + le) * crate::water::KPA_PER_M;
                    length += piece;
                    equivalent += le;
                }
                let rise = (t.net.nodes[end].at[2] - t.net.nodes[t.root].at[2]) / 1000.0;
                let left = self.pressure.map(|p| p - loss - rise * crate::water::KPA_PER_M);
                json!({
                    "to": t.fixtures.get(&end).and_then(|f| f.first()).map(|f| f.id),
                    "length_m": round(length, 100.0),
                    "fittings": fittings,
                    "equivalent_length_m": round(equivalent, 100.0),
                    "loss_kpa": round(loss, 100.0),
                    "rise_m": round(rise, 100.0),
                    "end_kpa": left.map(|x| round(x, 100.0)),
                    "ok": left.map(|x| x + 1e-9 >= self.rules.min_use_kpa),
                })
            }
        };
        (found, critical, warnings)
    }
}

/// The edges from the start out to node `end`, in that order.
fn path_to(t: &Tree, end: usize) -> Vec<usize> {
    let mut out = Vec::new();
    let mut at = end;
    let mut guard = 0usize;
    while let Some(e) = t.parent[at] {
        out.push(e);
        at = t.near(e);
        guard += 1;
        if guard > t.net.edges.len() {
            break;
        }
    }
    out.reverse();
    out
}

/// The kind of fitting the solver placed between pipes `a` and `b`, as equivalent lengths name it: `elbow90` or
/// `elbow45` by its angle, `tee_through` or `tee_side` by whether the way goes on straight (a wye and a cross count as
/// a tee); none where none joins them, or they are one pipe.
pub fn fitting_between(m: &Model, a: Id, b: Id) -> Option<String> {
    if a == b {
        return None;
    }
    let (ga, gb): (Guid, Guid) = (m.elements.guid(a)?, m.elements.guid(b)?);
    let look = m.lookup();
    for id in look.referrers(&ga) {
        let Some(Element::Component(c)) = m.elements.get(id) else { continue };
        let Some(f) = &c.fitting else { continue };
        let (Some(i), Some(j)) = (f.joins.iter().position(|g| *g == Some(ga)), f.joins.iter().position(|g| *g == Some(gb))) else {
            continue;
        };
        let role = m.families.get(&c.family).and_then(|fam| fam.routing.clone())?;
        use super::Part;
        return match role.part {
            Part::Elbow => {
                let angle = role.angle.as_ref().and_then(|n| c.params.get(n)).and_then(Value::as_f64).unwrap_or(90.0);
                Some(if angle > 67.5 { "elbow90" } else { "elbow45" }.to_string())
            }
            Part::Tee | Part::Wye | Part::Cross => {
                // Connectors 1 and 2 are the run through (and 3 and 4 a cross's other).
                let pair = |k: usize| k / 2;
                Some(if pair(i) == pair(j) { "tee_through" } else { "tee_side" }.to_string())
            }
            _ => None,
        };
    }
    None
}

/// Drains on a system: each pipe's fixture units from the fixtures beyond it, its role (a stack where it stands, a
/// building drain where a stack is beyond it or it starts at the outlet, else a branch), and the smallest DN of the code's
/// tables, at its own slope, never smaller than what flows into it; then the smallest size of its segment that holds it.
pub struct Drain<'a> {
    pub rules: &'a crate::drainage::DrainageRules,
    pub floors: Option<u32>,
}

impl Drain<'_> {
    pub fn size(&self, m: &Model, t: &Tree) -> (Vec<Found>, BTreeMap<usize, Load>, Vec<String>) {
        use crate::drainage::Role;
        let library = m.rules::<crate::plumbing::Fixtures>();
        let mut warnings = t.warnings.clone();
        let own = own_loads(m, t, &mut warnings);
        // A pipe that isn't horizontal stands: a stack.
        let stack_edge = |e: usize| !super::slope::horizontal(m, t.net.edges[e].element);
        let floors = self.floors.unwrap_or_else(|| floors_spanned(m, t));
        // Summed from the far ends in, each edge's size found as it goes, so a pipe is never smaller than what flows in.
        let mut node_load: Vec<Load> = own.clone();
        let mut loads = BTreeMap::new();
        let mut dn_of: BTreeMap<Id, f64> = BTreeMap::new();
        let mut role_of: BTreeMap<Id, Role> = BTreeMap::new();
        let mut units_of: BTreeMap<Id, f64> = BTreeMap::new();
        let root_runs: BTreeSet<Id> = t
            .net
            .edges
            .iter()
            .enumerate()
            .filter(|(i, e)| t.parent.contains(&Some(*i)) && (e.from == t.root || e.to == t.root))
            .map(|(_, e)| e.element)
            .collect();
        for e in t.edges_outward_last() {
            let (far, near) = (t.far(e), t.near(e));
            let id = t.net.edges[e].element;
            let mut l = node_load[far].clone();
            let units: f64 = l.kinds.iter().map(|(k, n)| library.fixture(k).map_or(0.0, |f| f.uhc) * n).sum();
            let is_stack = stack_edge(e);
            let role = if is_stack {
                Role::Stack
            } else if l.stack || root_runs.contains(&id) {
                Role::Main
            } else {
                Role::Branch
            };
            let slope = super::slope::of(m, id).map_or(0.0, |(f, _, _)| f.abs());
            let floor = l.fixture_dn.max(l.below_dn);
            if units > 0.0 {
                match self.rules.smallest(units, slope, role, floors, floor) {
                    Some(dn) => {
                        let d = dn_of.entry(id).or_insert(0.0);
                        *d = d.max(dn);
                    }
                    None => warnings.push(format!(
                        "pipe {id}: {units} UHC as a {} at {} % is more than the code's tables give (a blank in them means not allowed)",
                        role_word(role),
                        round(slope * 100.0, 10.0)
                    )),
                }
            }
            let u = units_of.entry(id).or_insert(0.0);
            *u = u.max(units);
            role_of.entry(id).or_insert(role);
            l.stack |= is_stack;
            l.below_dn = l.below_dn.max(dn_of.get(&id).copied().unwrap_or(0.0));
            loads.insert(e, l.clone());
            node_load[near].add(&l);
        }
        let mut found = Vec::new();
        for id in t.runs() {
            let mut reply = serde_json::Map::new();
            let role = role_of.get(&id).copied().unwrap_or(Role::Branch);
            reply.insert("id".into(), json!(id));
            reply.insert("units".into(), json!(units_of.get(&id).copied().unwrap_or(0.0)));
            reply.insert("role".into(), json!(role_word(role)));
            if let Some((f, _, _)) = super::slope::of(m, id).filter(|_| role != Role::Stack) {
                reply.insert("slope".into(), json!(round(f.abs(), 10_000.0)));
            }
            let Some(&dn) = dn_of.get(&id) else {
                found.push(Found { id, dn: None, reply, not: None });
                continue;
            };
            reply.insert("code_dn".into(), json!(dn));
            let (sizes, own) = sizes_for(m, id, None);
            let pick = sizes.iter().find(|(d, _, _)| *d + 1e-9 >= dn).map(|z| z.0);
            let (dn_set, not) = match (pick, own) {
                (Some(d), true) => (Some(d), None),
                (None, true) => {
                    warnings.push(format!("pipe {id}: its type's segments list no size of DN {dn} or larger"));
                    (None, None)
                }
                (_, false) => (Some(dn), Some("its type has no routing preference: its size is its type's".to_string())),
            };
            if let Some(d) = dn_set {
                reply.insert("dn".into(), json!(d));
            }
            found.push(Found { id, dn: dn_set, reply, not });
        }
        warnings.extend(super::slope::below_least(m, &t.runs()));
        (found, loads, warnings)
    }
}

fn role_word(r: crate::drainage::Role) -> &'static str {
    match r {
        crate::drainage::Role::Branch => "branch",
        crate::drainage::Role::Main => "main",
        crate::drainage::Role::Stack => "stack",
    }
}

/// How many of the model's levels the tree spans, from its lowest point to its highest: a stack's floors. At least one.
fn floors_spanned(m: &Model, t: &Tree) -> u32 {
    let zs: Vec<f64> = t.order.iter().map(|n| t.net.nodes[*n].at[2]).collect();
    let (lo, hi) = zs.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), z| (a.min(*z), b.max(*z)));
    let n = m.levels().iter().filter(|(_, l)| l.elevation >= lo - 1.0 && l.elevation <= hi + 1.0).count();
    u32::try_from(n.max(1)).unwrap_or(1)
}

/// Vents on a system: each vent pipe's units are those of the drain where its vents join it, summed from the drain
/// toward the vent's open end; a horizontal vent is a branch vent (by its units and whether a water closet is among them),
/// one that stands a vent stack, by the DN of the drain it serves and its length to the open end.
pub struct Vent<'a> {
    pub rules: &'a crate::drainage::DrainageRules,
}

impl Vent<'_> {
    pub fn size(
        &self,
        m: &Model,
        vent: &Tree,
        drain: &Tree,
        drain_loads: &BTreeMap<usize, Load>,
        drain_dns: &BTreeMap<Id, f64>,
    ) -> (Vec<Found>, Vec<String>) {
        let library = m.rules::<crate::plumbing::Fixtures>();
        let mut warnings = vent.warnings.clone();
        // What passes each drain node: the load of its edge toward the outlet.
        let mut at_drain: BTreeMap<usize, (f64, bool, f64)> = BTreeMap::new();
        for (&e, l) in drain_loads {
            let far = drain.far(e);
            let units: f64 = l.kinds.iter().map(|(k, n)| library.fixture(k).map_or(0.0, |f| f.uhc) * n).sum();
            let dn = drain_dns.get(&drain.net.edges[e].element).copied().unwrap_or(0.0);
            at_drain.insert(far, (units, l.wc, dn));
        }
        // Each vent node where a drain is, with what passes it.
        let mut node: Vec<(f64, bool, f64)> = vec![(0.0, false, 0.0); vent.net.nodes.len()];
        let mut joins = 0usize;
        for &n in &vent.order {
            if let Some(&(u, wc, dn)) = at_drain.get(&n) {
                node[n] = (u, wc, dn);
                joins += 1;
            }
        }
        if joins == 0 {
            warnings.push("no vent pipe meets the drain: give `drain` the system the vents join, and draw them to its pipes".into());
        }
        let mut sums: BTreeMap<usize, (f64, bool, f64, f64)> = BTreeMap::new();
        let mut deepest = vec![0.0f64; vent.net.nodes.len()];
        for e in vent.edges_outward_last() {
            let (far, near) = (vent.far(e), vent.near(e));
            let (u, wc, dn) = node[far];
            let len = vent.net.edges[e].length.unwrap_or(0.0) + deepest[far];
            sums.insert(e, (u, wc, dn, len));
            node[near] = (node[near].0 + u, node[near].1 || wc, node[near].2.max(dn));
            deepest[near] = deepest[near].max(len);
        }
        let mut found = Vec::new();
        for (id, edges) in run_edges(vent) {
            let (u, wc, served, length) =
                edges.iter().filter_map(|e| sums.get(e)).fold((0.0f64, false, 0.0f64, 0.0f64), |a: (f64, bool, f64, f64), b| {
                    (a.0.max(b.0), a.1 || b.1, a.2.max(b.2), a.3.max(b.3))
                });
            let mut reply = serde_json::Map::new();
            reply.insert("id".into(), json!(id));
            reply.insert("units".into(), json!(u));
            if u <= 0.0 {
                found.push(Found { id, dn: None, reply, not: None });
                continue;
            }
            let stands = !super::slope::horizontal(m, id);
            let dn = if stands && served > 0.0 {
                reply.insert("role".into(), json!("vent_stack"));
                reply.insert("length_m".into(), json!(round(length / 1000.0, 100.0)));
                self.rules.vent_stack(served, u, length / 1000.0)
            } else {
                reply.insert("role".into(), json!("branch_vent"));
                self.rules.branch_vent(u, wc)
            };
            let Some(dn) = dn else {
                warnings.push(format!("vent {id}: {u} UHC is more than the code's vent tables give"));
                found.push(Found { id, dn: None, reply, not: None });
                continue;
            };
            reply.insert("code_dn".into(), json!(dn));
            let (sizes, own) = sizes_for(m, id, None);
            let pick = sizes.iter().find(|(d, _, _)| *d + 1e-9 >= dn).map(|z| z.0);
            let (dn_set, not) = match (pick, own) {
                (Some(d), true) => (Some(d), None),
                (None, true) => (None, None),
                (_, false) => (Some(dn), Some("its type has no routing preference: its size is its type's".to_string())),
            };
            if let Some(d) = dn_set {
                reply.insert("dn".into(), json!(d));
            }
            found.push(Found { id, dn: dn_set, reply, not });
        }
        (found, warnings)
    }
}

/// Storm drains on a system: the roof drains beyond each pipe, each `per_drain` L/min; a horizontal pipe by Manning at its
/// own slope (two thirds full, the code's roughness), a downpipe by the code's charts for its length; then the smallest
/// size of its segment whose inside is at least that.
pub struct Storm<'a> {
    pub rules: &'a crate::storm::StormRules,
    pub per_drain: f64,
    pub n: f64,
    pub outlet: crate::storm::Outlet,
    pub gutter: f64,
}

impl Storm<'_> {
    pub fn size(&self, m: &Model, t: &Tree) -> (Vec<Found>, Vec<String>) {
        let mut warnings = t.warnings.clone();
        let own = own_loads(m, t, &mut warnings);
        let loads = edge_loads(t, &own, &|_| false);
        let mut found = Vec::new();
        for (id, edges) in run_edges(t) {
            let drains = edges.iter().filter_map(|e| loads.get(e)).map(|l| l.drains).fold(0.0, f64::max);
            let q = drains * self.per_drain;
            let mut reply = serde_json::Map::new();
            reply.insert("id".into(), json!(id));
            reply.insert("drains".into(), json!(drains));
            reply.insert("flow_lpm".into(), json!(round(q, 100.0)));
            if q <= 0.0 {
                found.push(Found { id, dn: None, reply, not: None });
                continue;
            }
            let need = match super::slope::of(m, id).filter(|_| super::slope::horizontal(m, id)) {
                Some((fall, _, _)) => {
                    let slope = fall.abs();
                    reply.insert("kind".into(), json!("horizontal"));
                    reply.insert("slope".into(), json!(round(slope, 10_000.0)));
                    if slope + 1e-9 < self.rules.min_slope {
                        warnings.push(format!(
                            "pipe {id} falls {} %: the code's least is {} %, so it isn't sized",
                            round(slope * 100.0, 100.0),
                            self.rules.min_slope * 100.0
                        ));
                        found.push(Found { id, dn: None, reply, not: None });
                        continue;
                    }
                    crate::storm::horizontal_diameter(q, slope, self.n)
                }
                None => {
                    reply.insert("kind".into(), json!("downpipe"));
                    let len = m.elements.get(id).and_then(|e| m.run_geom(e)).map_or(0.0, |g| g.length()) / 1000.0;
                    match crate::storm::downpipe_by(self.rules, self.outlet, q, self.gutter, len) {
                        Ok(d) => d.diameter.max(self.rules.min_downpipe),
                        Err(_) => {
                            warnings.push(format!("downpipe {id}: off the code's charts (its length, the gutter's depth or the flow)"));
                            found.push(Found { id, dn: None, reply, not: None });
                            continue;
                        }
                    }
                }
            };
            reply.insert("inside_mm".into(), json!(round(need, 10.0)));
            let (sizes, own) = sizes_for(m, id, None);
            let pick = sizes.iter().find(|(_, inner, _)| *inner + 1e-9 >= need).map(|z| z.0);
            let (dn, not) = match (pick, own) {
                (Some(d), true) => (Some(d), None),
                (None, true) => {
                    warnings.push(format!("pipe {id}: its type's segments have none {need:.0} mm inside or more"));
                    (None, None)
                }
                (_, false) => (None, Some("its type has no routing preference: its size is its type's".to_string())),
            };
            if let Some(d) = dn {
                reply.insert("dn".into(), json!(d));
            }
            found.push(Found { id, dn, reply, not });
        }
        warnings.extend(super::slope::below_least(m, &t.runs()));
        (found, warnings)
    }
}
