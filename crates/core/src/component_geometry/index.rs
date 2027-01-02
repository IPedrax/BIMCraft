//! A revision-updated grid of placed family geometry. A draw takes a small snapshot of its
//! candidates, releasing the index before building or drawing any pieces.
use super::{Component, Key, Model};
use crate::bounds::Bounds;
use crate::family::Family;
use crate::hosting::Placement;
use crate::ids::{Guid, Id, RevisionSnapshot};
use crate::model::{Element, Types};
use crate::shared::Identity;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Candidate {
    pub(crate) key: Arc<Key>,
    pub(crate) forms: bool,
    pub(crate) model_lines: bool,
    pub(crate) placement: Placement,
    pub(super) bounds: Bounds,
}

pub(crate) type Candidates = BTreeMap<Id, Candidate>;

#[derive(Clone, Copy)]
pub(crate) struct Query {
    pub(crate) window: Option<[f64; 4]>,
    /// View depth and highest visible form. Ceiling plans have no component forms or model lines.
    pub(crate) heights: Option<[f64; 2]>,
    pub(crate) level: Option<Guid>,
    pub(crate) cut: Option<f64>,
}

impl Query {
    pub(super) fn reaches(self, bounds: Bounds, over_cut: bool) -> bool {
        let Some([bottom, top]) = self.heights else { return false };
        match bounds {
            Bounds::Unknown => true,
            Bounds::Empty => false,
            Bounds::Box([lo, hi]) => {
                hi[2] > bottom
                    && lo[2] <= top
                    && (over_cut || self.cut.is_none_or(|cut| lo[2] < cut))
                    && self.window.is_none_or(|[x0, y0, x1, y1]| hi[0] >= x0 && lo[0] <= x1 && hi[1] >= y0 && lo[1] <= y1)
            }
        }
    }

    /// Whether a fitting of a pipe that follows the ground shows, which a plan sees with its pipe however deep it lies.
    fn reaches_buried(self, bounds: Bounds) -> bool {
        let (Some([_, top]), Some(_)) = (self.heights, self.level) else { return false };
        Self { heights: Some([f64::NEG_INFINITY, top]), cut: None, ..self }.reaches(bounds, true)
    }

    fn reaches_model_lines(self, bounds: Bounds) -> bool {
        let (Some([depth, _]), Some(cut)) = (self.heights, self.cut) else { return false };
        let heights = Some([depth - crate::model::TOL, cut + crate::model::TOL]);
        Self { heights, cut: None, ..self }.reaches(bounds, true)
    }
}

fn shown_over_cut(m: &Model, c: &Component) -> bool {
    let category = m.families.get(&c.family).and_then(|f| crate::graphics::component_category(f.category));
    category.is_some_and(crate::view_range::shown_over_cut)
}

/// A label can select any nested family of its category. Keep the host eligible for
/// level symbols even when the selected family's forms are outside the plan window.
fn may_draw_symbols(f: &Family) -> bool {
    !f.symbols.is_empty() || (!f.nested_instances.is_empty() && f.nested.iter().any(|n| may_draw_symbols(&n.family)))
}

fn has_plan_marks(f: &Family) -> bool {
    crate::plants::generic::draws(f) || crate::irrigation::symbol::draws(f) || may_draw_symbols(f)
}

fn local_forms(m: &Model, c: &Component) -> Bounds {
    if m.families.get(&c.family).is_some_and(|f| f.forms.is_empty() && f.nested_instances.is_empty() && f.adaptive.is_none()) {
        Bounds::Empty
    } else {
        super::local_envelope(m, c).map_or(Bounds::Unknown, Bounds::Box)
    }
}

fn local_model_lines(m: &Model, c: &Component) -> Bounds {
    if !m.families.get(&c.family).is_some_and(|f| !f.model_lines.is_empty()) {
        return Bounds::Empty;
    }
    let lines = m.component_local_model_lines(c);
    let mut points = lines
        .iter()
        .filter(|(_, vis, _)| vis.is_none_or(|v| v.plan && !v.only_when_cut))
        .flat_map(|(ends, _, _)| ends.iter().copied())
        .peekable();
    if points.peek().is_none() { Bounds::Empty } else { crate::bounds::padded(points) }
}

/// The local model-line ends are already mirrored.
pub(crate) fn model_line_bounds(m: &Model, c: &Component) -> Bounds {
    placed(&m.component_placement(c), false, local_model_lines(m, c))
}

fn union(a: Bounds, b: Bounds) -> Bounds {
    match (a, b) {
        (Bounds::Empty, b) | (b, Bounds::Empty) => b,
        (Bounds::Box([a, b]), Bounds::Box([c, d])) => {
            Bounds::Box([std::array::from_fn(|i| a[i].min(c[i])), std::array::from_fn(|i| b[i].max(d[i]))])
        }
        _ => Bounds::Unknown,
    }
}

fn placed(placement: &Placement, mirrored: bool, local: Bounds) -> Bounds {
    match local {
        Bounds::Box(b) => crate::bounds::place_box(placement, b, mirrored),
        other => other,
    }
}

fn cells([x0, y0, x1, y1]: [f64; 4], limit: u64) -> Option<Vec<(i64, i64)>> {
    let cell = |v: f64| (v / 4096.0).floor() as i64;
    let (x0, y0, x1, y1) = (cell(x0), cell(y0), cell(x1), cell(y1));
    if x1 < x0 || y1 < y0 || x1.abs_diff(x0).saturating_add(1).saturating_mul(y1.abs_diff(y0).saturating_add(1)) > limit {
        return None;
    }
    Some((x0..=x1).flat_map(|x| (y0..=y1).map(move |y| (x, y))).collect())
}

#[cfg_attr(test, derive(Debug, PartialEq))]
struct Placed {
    key: Arc<Key>,
    forms: Bounds,
    model_lines: Bounds,
    placement: Placement,
    over_cut: bool,
    /// A fitting of a pipe that follows the ground ([`crate::irrigation::follow::fits`]).
    buried: bool,
    symbols: Option<Guid>,
    dependencies: Vec<(Guid, Option<Id>)>,
    cells: Option<Vec<(i64, i64)>>,
    hosted: bool,
}

type PlantGrowth = ((f64, f64), Option<f64>, Option<String>);

struct Index {
    state: (u64, u64),
    revisions: RevisionSnapshot,
    types: Identity<Types>,
    plant_growth: BTreeMap<(String, String), PlantGrowth>,
    placed: BTreeMap<Id, Placed>,
    locals: BTreeMap<Arc<Key>, ((Bounds, Bounds), usize)>,
    grid: HashMap<(i64, i64), HashSet<Id>>,
    large: BTreeSet<Id>,
    symbols: BTreeMap<Guid, BTreeSet<Id>>,
    dependents: BTreeMap<Guid, BTreeSet<Id>>,
    known: BTreeMap<Id, BTreeMap<Guid, usize>>,
    #[cfg(test)]
    refreshed: usize,
}

fn discard(table: &mut HashMap<(i64, i64), HashSet<Id>>, key: &(i64, i64), id: Id) {
    #[cfg(test)]
    REMOVALS.with(|n| n.set(n.get() + 1));
    if let Some(ids) = table.get_mut(key) {
        ids.remove(&id);
        if ids.is_empty() {
            table.remove(key);
        }
    }
}
fn unrefer(table: &mut BTreeMap<Guid, BTreeSet<Id>>, key: &Guid, id: Id) {
    if let Some(ids) = table.get_mut(key) {
        ids.remove(&id);
        if ids.is_empty() {
            table.remove(key);
        }
    }
}

impl Index {
    fn new(m: &Model) -> Self {
        let mut plant_growth = BTreeMap::new();
        for (family, f) in m.families.iter().filter(|(_, f)| crate::plants::generic::grows(f)) {
            for (ty, plant) in &f.plants {
                if plant.plant.is_some() {
                    plant_growth.insert((family.clone(), ty.clone()), crate::plants::generic::mature(m, f, ty));
                }
            }
        }
        let mut index = Self {
            state: m.elements.state(),
            revisions: m.elements.revision_snapshot(),
            types: m.types.identity(),
            plant_growth,
            placed: Default::default(),
            locals: Default::default(),
            grid: Default::default(),
            large: Default::default(),
            symbols: Default::default(),
            dependents: Default::default(),
            known: Default::default(),
            #[cfg(test)]
            refreshed: 0,
        };
        for (&id, e) in m.elements.iter() {
            if let Element::Component(c) = e {
                index.put(m, id, c);
            }
        }
        index
    }
    fn put(&mut self, m: &Model, id: Id, c: &Component) {
        #[cfg(test)]
        {
            self.refreshed += 1;
        }
        let key = m.shape_key(c);
        let key = self.locals.get_key_value(&key).map(|(key, _)| Arc::clone(key)).unwrap_or_else(|| Arc::new(key));
        let ((forms, model_lines), uses) =
            self.locals.entry(Arc::clone(&key)).or_insert_with(|| ((local_forms(m, c), local_model_lines(m, c)), 0));
        *uses += 1;
        let placement = m.component_placement(c);
        let forms = placed(&placement, c.mirrored, *forms);
        let model_lines = placed(&placement, false, *model_lines);
        let cells = match union(forms, model_lines) {
            Bounds::Empty => Some(Vec::new()),
            Bounds::Unknown => None,
            Bounds::Box([lo, hi]) => cells([lo[0], lo[1], hi[0], hi[1]], 256),
        };
        match &cells {
            Some(cells) => {
                for &cell in cells {
                    self.grid.entry(cell).or_default().insert(id);
                }
            }
            None => {
                self.large.insert(id);
            }
        }
        let symbols = m.families.get(&c.family).is_some_and(has_plan_marks).then_some(c.level);
        if let Some(level) = symbols {
            self.symbols.entry(level).or_default().insert(id);
        }
        let mut refs = BTreeSet::from([c.level]);
        if let Some(host) = c.host {
            let owner = host.host.guid();
            refs.insert(owner);
            if let Some(host) = m.elements.get(owner) {
                refs.extend(host.refs());
                // Each host roof and its level can change which part of the next slope remains.
                if let Element::Roof(roof) = host
                    && let Ok(hosts) = m.roof_hosts(roof.join)
                {
                    for (join, other) in hosts {
                        refs.extend([join, other.level]);
                    }
                }
            }
        }
        // A fitting shows with its pipe where that follows the ground: found again when its pipes change.
        if let Some(f) = &c.fitting {
            refs.extend(f.joins.iter().flatten().copied());
        }
        let dependencies = refs
            .into_iter()
            .filter(|g| !g.is_nil() && Some(*g) != m.elements.guid(id))
            .map(|g| {
                self.dependents.entry(g).or_default().insert(id);
                let own = m.elements.id(g);
                if let Some(owner) = own {
                    *self.known.entry(owner).or_default().entry(g).or_default() += 1;
                }
                (g, own)
            })
            .collect();
        self.placed.insert(
            id,
            Placed {
                key,
                forms,
                model_lines,
                placement,
                over_cut: shown_over_cut(m, c),
                buried: crate::irrigation::follow::fits(m, c),
                symbols,
                dependencies,
                cells,
                hosted: c.host.is_some(),
            },
        );
    }
    fn remove(&mut self, id: Id) -> Option<Arc<Key>> {
        let entry = self.placed.remove(&id)?;
        if let Some((_, n)) = self.locals.get_mut(&entry.key) {
            *n -= 1;
        }
        if let Some(cells) = entry.cells {
            for cell in cells {
                discard(&mut self.grid, &cell, id);
            }
        } else {
            self.large.remove(&id);
        }
        if let Some(level) = entry.symbols {
            unrefer(&mut self.symbols, &level, id);
        }
        for (g, owner) in entry.dependencies {
            unrefer(&mut self.dependents, &g, id);
            if let Some(owner) = owner
                && let Some(refs) = self.known.get_mut(&owner)
            {
                if let Some(count) = refs.get_mut(&g) {
                    *count -= 1;
                    if *count == 0 {
                        refs.remove(&g);
                    }
                }
                if refs.is_empty() {
                    self.known.remove(&owner);
                }
            }
        }
        Some(entry.key)
    }

    fn update(&mut self, m: &Model) {
        // A plant database edit can resize plants without changing their elements or families.
        let mut resized = BTreeSet::new();
        for ((family, ty), was) in &mut self.plant_growth {
            let now = crate::plants::generic::mature(m, &m.families[family], ty);
            if now != *was {
                *was = now;
                resized.insert((family.as_str(), ty.as_str()));
            }
        }
        if self.state == m.elements.state() && self.types.is_of(&m.types) && resized.is_empty() {
            return;
        }
        let revisions = m.elements.revision_snapshot();
        let mut changed = revisions.changed_since(&self.revisions);
        if !resized.is_empty() {
            changed.extend(self.placed.iter().filter_map(|(&id, p)| {
                let key = &p.key;
                resized.contains(&(key.0.as_str(), key.1.as_str())).then_some(id)
            }));
        }
        let mut owners = BTreeSet::<Id>::new();
        for &id in &changed {
            let previous = self.known.get(&id).into_iter().flat_map(|refs| refs.keys().copied());
            for g in m.elements.guid(id).into_iter().chain(previous) {
                if let Some(ids) = self.dependents.get(&g) {
                    owners.extend(ids);
                }
            }
        }
        changed.extend(owners);
        if !self.types.is_of(&m.types) {
            changed.extend(self.placed.iter().filter(|(_, e)| e.hosted).map(|(&id, _)| id));
        }
        let mut removed = Vec::new();
        for id in changed {
            removed.extend(self.remove(id));
            if let Some(Element::Component(c)) = m.elements.get(id) {
                self.put(m, id, c);
            }
        }
        for key in removed {
            if self.locals.get(&key).is_some_and(|(_, uses)| *uses == 0) {
                self.locals.remove(&key);
            }
        }
        self.types = m.types.identity();
        self.revisions = revisions;
        self.state = m.elements.state();
    }
    fn query(&self, query: Query) -> Candidates {
        #[cfg(test)]
        QUERY.with(|q| q.set((0, 0)));
        let mut ids = if query.heights.is_none() {
            BTreeSet::new()
        } else if let Some(cells) = query.window.and_then(|w| cells(w, (self.placed.len() as u64).clamp(256, 65_536))) {
            let mut ids = self.large.clone();
            #[cfg(test)]
            QUERY.with(|q| q.set((cells.len(), 0)));
            for cell in cells {
                if let Some(found) = self.grid.get(&cell) {
                    ids.extend(found);
                }
            }
            ids
        } else {
            self.placed.keys().copied().collect()
        };
        if let Some(marked) = query.level.and_then(|level| self.symbols.get(&level)) {
            ids.extend(marked);
        }
        #[cfg(test)]
        QUERY.with(|q| q.set((q.get().0, ids.len())));
        ids.into_iter()
            .filter_map(|id| {
                let p = self.placed.get(&id)?;
                let forms = query.reaches(p.forms, p.over_cut) || p.buried && query.reaches_buried(p.forms);
                let model_lines = query.reaches_model_lines(p.model_lines);
                (forms || model_lines || p.symbols.is_some() && p.symbols == query.level)
                    .then(|| (id, Candidate { key: Arc::clone(&p.key), forms, model_lines, placement: p.placement, bounds: p.forms }))
            })
            .collect()
    }
}

type Slot = Arc<Mutex<Option<Index>>>;
type Generation = (Identity<BTreeMap<String, Family>>, Slot);
#[derive(Default, Clone)]
pub(crate) struct Store(Arc<Mutex<Vec<Generation>>>);

fn slot(m: &Model) -> Slot {
    let mut generations = m.derived.component_index.0.lock().unwrap_or_else(|p| p.into_inner());
    if let Some((_, index)) = generations.iter().find(|(id, _)| id.is_of(&m.families)) {
        return Arc::clone(index);
    }
    generations.retain(|(identity, _)| identity.alive());
    if generations.len() == 4 {
        generations.remove(0);
    }
    let slot = Arc::new(Mutex::new(None));
    generations.push((m.families.identity(), Arc::clone(&slot)));
    slot
}

pub(crate) fn candidates(m: &Model, query: Query) -> Candidates {
    let slot = slot(m);
    let mut guard = slot.lock().unwrap_or_else(|error| {
        let mut guard = error.into_inner();
        *guard = None;
        slot.clear_poison();
        guard
    });
    let index = guard.get_or_insert_with(|| Index::new(m));
    index.update(m);
    index.query(query)
}

#[cfg(test)]
pub(crate) fn scan(m: &Model, query: Query) -> Candidates {
    m.elements
        .iter()
        .filter_map(|(&id, e)| {
            let Element::Component(c) = e else { return None };
            let placement = m.component_placement(c);
            let bounds = placed(&placement, c.mirrored, local_forms(m, c));
            let forms =
                query.reaches(bounds, shown_over_cut(m, c)) || crate::irrigation::follow::fits(m, c) && query.reaches_buried(bounds);
            let marked = query.level == Some(c.level) && m.families.get(&c.family).is_some_and(has_plan_marks);
            let model_lines = query.reaches_model_lines(model_line_bounds(m, c));
            (forms || model_lines || marked)
                .then(|| (id, Candidate { key: Arc::new(m.shape_key(c)), forms, model_lines, placement, bounds }))
        })
        .collect()
}

#[cfg(test)]
thread_local! {
    pub(crate) static QUERY: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
    pub(crate) static REMOVALS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn stats(m: &Model) -> (usize, usize) {
    let slot = slot(m);
    let kept = slot.lock().unwrap();
    let index = kept.as_ref().unwrap();
    (index.refreshed, index.locals.len())
}

#[cfg(test)]
pub(crate) fn check_fresh(m: &Model) {
    let slot = slot(m);
    let kept = slot.lock().unwrap();
    let index = kept.as_ref().unwrap();
    let fresh = Index::new(m);
    assert_eq!(index.placed, fresh.placed);
    assert_eq!(index.locals, fresh.locals);
    assert_eq!(index.grid, fresh.grid);
    assert_eq!(index.large, fresh.large);
    assert_eq!(index.symbols, fresh.symbols);
    assert_eq!(index.dependents, fresh.dependents);
    assert_eq!(index.known, fresh.known);
}
