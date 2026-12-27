//! The ports of a model's carriers, indexed where they stand, and the joints an edit touched.
//!
//! A port is where a carrier may join another: a pipe's, duct's, tray's or conduit's end, or a component's connector of one
//! of them (a fitting's, an accessory's, a fixture's), with the direction out of what it ends. Ports within [`TOL`] of each other meet at a joint. The
//! index ([`Ports`]) holds them by cell of a millimetre grid, in buckets behind `Arc`s, and each element's own, by chunk of
//! ids, so a model's copy shares all but what an edit touched. It is kept with the model (`Model::ports`) and brought up
//! to date from the model it was copied from by the ids a command touched, never made again of every element unless the
//! levels, the types, the codes or the families changed (tests hold the two equal).
//!
//! [`dirty`] is what an edit asks of it: the joints at the ports, before and after, of what changed. Nothing here walks
//! the model: the cost of an edit is what is near it (`docs/areas/building-codes.md`, "Every check is fast").

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use super::Carrier;
use crate::ids::Changed;
use crate::model::{Element, Id, Model, TOL};

/// Cells per bucket along each axis, as a shift: buckets of 4,096 mm.
const BUCKET: u32 = 12;
/// Ids per chunk of each element's own ports, as a shift.
const CHUNK: u32 = 10;
/// The farthest a port may be from the origin, mm: a point past it (or not finite) is in no cell.
const FAR: f64 = 1e9;
/// The most joints one edit dirties before [`dirty`] gives up and says everything did.
pub const MAX_DIRTY: usize = 20_000;

/// Which of an element's ports.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum End {
    Start,
    End,
    /// A component's connector, by its index among the family's.
    Connector(u16),
}

/// A port: an element's end or connector, where it stands, the way out of the element, and its carrier.
#[derive(Clone, Copy, Debug)]
pub struct Port {
    pub id: Id,
    pub end: End,
    pub at: [f64; 3],
    pub dir: [f64; 3],
    pub carrier: Carrier,
}

impl Port {
    /// The same port, numbers to the bit.
    fn same(&self, o: &Port) -> bool {
        let bits = |a: &[f64; 3], b: &[f64; 3]| a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits());
        self.id == o.id && self.end == o.end && self.carrier == o.carrier && bits(&self.at, &o.at) && bits(&self.dir, &o.dir)
    }
}

type Cell = [i64; 3];

/// The cell a point is in: none past [`FAR`] or not finite.
fn cell(p: [f64; 3]) -> Option<Cell> {
    p.iter().all(|x| x.is_finite() && x.abs() < FAR).then(|| p.map(|x| (x / TOL).floor() as i64))
}

fn bucket(c: Cell) -> Cell {
    c.map(|x| x >> BUCKET)
}

/// The ports of element `e`: a routed run's two ends, or a component's connectors of a carrier, each with its place and
/// the way it faces. One whose geometry can't be worked out has none.
pub fn ports_of(m: &Model, id: Id, e: &Element) -> Vec<Port> {
    if let Element::Component(c) = e {
        if m.families.get(&c.family).is_none_or(|f| f.connectors.iter().all(|k| k.kind.carrier().is_none())) {
            return Vec::new();
        }
        return m
            .component_connectors(c)
            .into_iter()
            .enumerate()
            .filter_map(|(i, (k, at, dir))| {
                Some(Port { id, end: End::Connector(u16::try_from(i).ok()?), at: at?, dir: dir?, carrier: k.kind.carrier()? })
            })
            .collect();
    }
    let Some((carrier, _)) = super::preference::routed(e) else { return Vec::new() };
    let Some(g) = m.run_geom(e) else { return Vec::new() };
    let course = crate::irrigation::follow::course(m, e).unwrap_or_else(|| vec![g.a, g.b]);
    let [a, b] = crate::irrigation::follow::ways(&course);
    vec![Port { id, end: End::Start, at: g.a, dir: a, carrier }, Port { id, end: End::End, at: g.b, dir: b, carrier }]
}

/// The ports of a model, by cell and by element.
#[derive(Clone, Debug, Default)]
pub struct Ports {
    /// Each bucket's cells and the ports in each, in order of id and end.
    buckets: BTreeMap<Cell, Arc<HashMap<Cell, Vec<Port>>>>,
    /// Each element's ports, by chunk of ids.
    of: BTreeMap<Id, Arc<BTreeMap<Id, Vec<Port>>>>,
}

impl Ports {
    /// The ports of every element of `m`.
    pub fn new(m: &Model) -> Ports {
        let mut out = Ports::default();
        for (&id, e) in m.elements.iter() {
            out.put(id, ports_of(m, id, e));
        }
        out
    }

    /// These ports brought up to `m`, where only the elements `ids` changed since they were made. A level among them moves
    /// every run on it, so the ports are made again.
    pub fn updated(&self, m: &Model, ids: &BTreeSet<Id>) -> Ports {
        let level = |id: &Id| matches!(m.elements.get(*id), Some(Element::Level(_)));
        if ids.iter().any(level) {
            return Ports::new(m);
        }
        let mut out = self.clone();
        for &id in ids {
            out.take(id);
            if let Some(e) = m.elements.get(id) {
                out.put(id, ports_of(m, id, e));
            }
        }
        out
    }

    fn put(&mut self, id: Id, ports: Vec<Port>) {
        if ports.is_empty() {
            return;
        }
        for p in &ports {
            let Some(c) = cell(p.at) else { continue };
            let b = Arc::make_mut(self.buckets.entry(bucket(c)).or_default());
            let list = b.entry(c).or_default();
            let at = list.partition_point(|q| (q.id, q.end) < (p.id, p.end));
            list.insert(at, *p);
        }
        Arc::make_mut(self.of.entry(id >> CHUNK).or_default()).insert(id, ports);
    }

    fn take(&mut self, id: Id) {
        let Some(chunk) = self.of.get_mut(&(id >> CHUNK)) else { return };
        let Some(old) = Arc::make_mut(chunk).remove(&id) else { return };
        if chunk.is_empty() {
            self.of.remove(&(id >> CHUNK));
        }
        for p in old {
            let Some(c) = cell(p.at) else { continue };
            let Some(b) = self.buckets.get_mut(&bucket(c)) else { continue };
            let b = Arc::make_mut(b);
            if let Some(list) = b.get_mut(&c) {
                list.retain(|q| q.id != id);
                if list.is_empty() {
                    b.remove(&c);
                }
            }
            if b.is_empty() {
                self.buckets.remove(&bucket(c));
            }
        }
    }

    /// Element `id`'s ports.
    pub fn of(&self, id: Id) -> &[Port] {
        self.of.get(&(id >> CHUNK)).and_then(|c| c.get(&id)).map_or(&[], Vec::as_slice)
    }

    /// The ports within `TOL` of `at`, in order of id and end.
    pub fn near(&self, at: [f64; 3]) -> Vec<Port> {
        let Some(c) = cell(at) else { return Vec::new() };
        let mut out = Vec::new();
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let n = [c[0] + dx, c[1] + dy, c[2] + dz];
                    let Some(list) = self.buckets.get(&bucket(n)).and_then(|b| b.get(&n)) else { continue };
                    out.extend(list.iter().filter(|p| dist(p.at, at) <= TOL).copied());
                }
            }
        }
        out.sort_by_key(|p| (p.id, p.end));
        out
    }

    /// How many ports it holds.
    pub fn len(&self) -> usize {
        self.of.values().map(|c| c.values().map(Vec::len).sum::<usize>()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.of.is_empty()
    }

    /// Every port, an element's together.
    pub fn iter(&self) -> impl Iterator<Item = &Port> {
        self.of.values().flat_map(|c| c.values().flatten())
    }

    /// The same as `other`, numbers to the bit: what the index brought up to date is held to.
    pub fn same(&self, other: &Ports) -> bool {
        let flat = |p: &Ports| -> Vec<(Cell, Vec<Port>)> {
            let mut v: Vec<(Cell, Vec<Port>)> = p.buckets.values().flat_map(|b| b.iter().map(|(c, l)| (*c, l.clone()))).collect();
            v.sort_by_key(|(c, _)| *c);
            v
        };
        let (a, b) = (flat(self), flat(other));
        let lists = |x: &[Port], y: &[Port]| x.len() == y.len() && x.iter().zip(y).all(|(p, q)| p.same(q));
        a.len() == b.len()
            && a.iter().zip(&b).all(|((c, x), (d, y))| c == d && lists(x, y))
            && self.of.len() == other.of.len()
            && self.of.iter().zip(&other.of).all(|((k, x), (l, y))| {
                k == l && x.len() == y.len() && x.iter().zip(y.iter()).all(|((i, p), (j, q))| i == j && lists(p, q))
            })
    }
}

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// A joint: where ports meet (or one stands alone, an open end), and those ports.
#[derive(Clone, Debug)]
pub struct Joint {
    pub at: [f64; 3],
    pub ports: Vec<Port>,
}

/// The joints the edit from `before` to `after` touched: those at the ports, before and after, of the elements it changed,
/// each once, with the ports `after` has there, and the ends of other runs a changed run passes over. None when it can't say (the edit changed the types, the codes, the families
/// or the levels, or more than [`MAX_DIRTY`] joints): what reads it then works over everything.
pub fn dirty(before: &Model, after: &Model) -> Option<Vec<Joint>> {
    let Changed::Ids(ids) = after.changed_since(before) else { return None };
    if !before.types.same_allocation(&after.types)
        || !before.codes.same_allocation(&after.codes)
        || !before.families.same_allocation(&after.families)
    {
        return None;
    }
    let level = |m: &Model, id: &Id| matches!(m.elements.get(*id), Some(Element::Level(_)));
    if ids.iter().any(|id| level(before, id) || level(after, id)) {
        return None;
    }
    let (was, now) = (before.ports(), after.ports());
    // Runs that follow edited ground: their ends moved with it.
    let touched: BTreeSet<Id> = ids.iter().copied().collect();
    let ids: Vec<Id> =
        ids.into_iter().chain(crate::irrigation::follow::followers(after, &touched).into_iter().filter(|f| !touched.contains(f))).collect();
    let mut seen: BTreeSet<Cell> = BTreeSet::new();
    let mut out = Vec::new();
    for id in &ids {
        for p in was.of(*id).iter().chain(now.of(*id)) {
            let Some(c) = cell(p.at) else { continue };
            // One joint for the ports a tolerance apart: the first port's cell stands for the cells round it.
            if (-1..=1).any(|dx| (-1..=1).any(|dy| (-1..=1).any(|dz| seen.contains(&[c[0] + dx, c[1] + dy, c[2] + dz])))) {
                continue;
            }
            seen.insert(c);
            out.push(Joint { at: p.at, ports: now.near(p.at) });
            if out.len() > MAX_DIRTY {
                return None;
            }
        }
    }
    // The ends of the runs that stayed which a changed run now passes over: it is parted there for them.
    let runs: Vec<(super::Carrier, crate::runs::Geom, Vec<[f64; 3]>)> = ids
        .iter()
        .filter_map(|id| {
            let e = after.elements.get(*id)?;
            Some((super::preference::routed(e)?.0, after.run_geom(e)?, crate::irrigation::follow::course(after, e)?))
        })
        .collect();
    if runs.is_empty() {
        return Some(out);
    }
    for p in now.iter().filter(|p| matches!(p.end, End::Start | End::End) && !ids.contains(&p.id)) {
        let on = |(carrier, g, course): &(super::Carrier, crate::runs::Geom, Vec<[f64; 3]>)| {
            *carrier == p.carrier
                && (0..2).all(|k| g.a[k].min(g.b[k]) - TOL <= p.at[k] && p.at[k] <= g.a[k].max(g.b[k]) + TOL)
                && crate::irrigation::follow::place(course, p.at).is_some_and(|x| x.off <= TOL)
        };
        let Some(c) = cell(p.at).filter(|_| runs.iter().any(on)) else { continue };
        if (-1..=1).any(|dx| (-1..=1).any(|dy| (-1..=1).any(|dz| seen.contains(&[c[0] + dx, c[1] + dy, c[2] + dz])))) {
            continue;
        }
        seen.insert(c);
        out.push(Joint { at: p.at, ports: now.near(p.at) });
        if out.len() > MAX_DIRTY {
            return None;
        }
    }
    Some(out)
}

/// Every joint of `m`: what [`dirty`] is held to, in tests, and what a whole solve starts from.
pub fn all_joints(m: &Model) -> Vec<Joint> {
    let ports = m.ports();
    let mut seen: BTreeSet<Cell> = BTreeSet::new();
    let mut out = Vec::new();
    for chunk in ports.of.values() {
        for list in chunk.values() {
            for p in list {
                let Some(c) = cell(p.at) else { continue };
                if (-1..=1).any(|dx| (-1..=1).any(|dy| (-1..=1).any(|dz| seen.contains(&[c[0] + dx, c[1] + dy, c[2] + dz])))) {
                    continue;
                }
                seen.insert(c);
                out.push(Joint { at: p.at, ports: ports.near(p.at) });
            }
        }
    }
    out
}

#[cfg(test)]
thread_local! {
    /// What [`Model::ports`] did on this thread: how many times it made the ports of every element, and how many elements'
    /// ports it brought up to date. A test reads it to see an edit cost what it touched.
    pub(crate) static WORK: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
}

impl Model {
    /// The ports of its carriers ([`Ports`]), kept with it until its elements, types or codes change, and brought up to date
    /// from the model it was copied from by what a command touched.
    pub fn ports(&self) -> Arc<Ports> {
        let make = || {
            #[cfg(test)]
            WORK.with(|w| w.set((w.get().0 + 1, w.get().1)));
            Ports::new(self)
        };
        let update = |parent: &Ports, ids: &BTreeSet<Id>| {
            #[cfg(test)]
            WORK.with(|w| w.set((w.get().0, w.get().1 + ids.len())));
            // Runs that follow the ground move with it, though a command that edits the ground never touches them.
            let more = crate::irrigation::follow::followers(self, ids);
            if more.is_empty() { parent.updated(self, ids) } else { parent.updated(self, &ids.union(&more).copied().collect()) }
        };
        let ports = self.derived.ports(&self.elements, (&self.types, &self.codes, &self.families), make, update);
        // Its twin, which tests hold it to: the ports of every element.
        #[cfg(test)]
        assert!(ports.same(&Ports::new(self)), "the ports brought up to date aren't the ones made of every element");
        ports
    }
}
