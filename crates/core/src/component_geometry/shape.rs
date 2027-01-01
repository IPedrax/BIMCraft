//! Default component geometry, shared by a model's copies and retained within a byte budget.
use super::{Component, Key, Model, Piece};
use crate::bounds::Bounds;
use crate::family::{Family, Fineness};
use crate::shared::{Identity, Shared};
use rayon::prelude::*;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, OnceLock};

pub(crate) struct Built {
    pub(super) pieces: Vec<Piece>,
    pub(super) bounds: Bounds,
    pub(super) heights: (f64, f64),
    pub(super) fineness: Fineness,
    pub(super) needs: crate::family::fineness::Needs,
    bytes: usize,
    /// What each of `pieces` covers seen from above, once a plan has asked: less than the triangles it is made of, so not
    /// counted in `bytes`.
    covers: OnceLock<Vec<Rings>>,
}

/// Rings without holes, in the family's axes.
pub(crate) type Rings = Vec<Vec<crate::geom::P2>>;

impl Built {
    pub(crate) fn pieces(&self) -> &[Piece] {
        &self.pieces
    }

    /// What each of its pieces covers seen from above, as `of` says, worked out once and kept with it from draw to draw.
    pub(crate) fn covers(&self, of: impl Fn(&Piece) -> Rings) -> &[Rings] {
        self.covers.get_or_init(|| self.pieces.iter().map(of).collect())
    }

    fn new(model: &Model, component: &Component) -> Self {
        #[cfg(test)]
        super::DEFAULT_BUILDS.with(|n| n.set(n.get() + 1));
        let (pieces, needs) = crate::family::fineness::recording(|| Fineness::DEFAULT.scoped(|| model.component_family_pieces(component)));
        Self::from_pieces(pieces, Fineness::DEFAULT, needs)
    }

    pub(super) fn cut(model: &Model, component: &Component, own: &Self) -> Result<Option<Self>, String> {
        Ok(crate::project_geometry::cut_pieces(model, component, &own.pieces)?.map(|pieces| Self::from_pieces(pieces, own.fineness, None)))
    }

    pub(super) fn from_pieces(pieces: Vec<Piece>, fineness: Fineness, needs: crate::family::fineness::Needs) -> Self {
        let bounds = if pieces.is_empty() {
            Bounds::Empty
        } else {
            crate::bounds::padded(pieces.iter().flat_map(|p| {
                let tris = p.tris.iter().flatten().copied();
                let rings = std::iter::once(&p.outline).chain(&p.holes).flatten();
                // Upright plans use the outline independently of the triangles.
                tris.chain(rings.flat_map(|q| [[q.0, q.1, p.bottom], [q.0, q.1, p.top]]))
            }))
        };
        let heights = pieces.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p.bottom), hi.max(p.top)));
        let bytes = piece_bytes(&pieces);
        Self { pieces, bounds, heights, fineness, needs, bytes, covers: OnceLock::new() }
    }
}

fn piece_bytes(pieces: &Vec<Piece>) -> usize {
    size_of::<Built>()
        + allocated(pieces)
        + pieces
            .iter()
            .map(|p| {
                allocated(&p.tris)
                    + allocated(&p.outline)
                    + allocated(&p.holes)
                    + p.holes.iter().map(allocated).sum::<usize>()
                    + p.material.capacity()
                    + allocated(&p.nested)
                    + allocated(&p.path)
                    + allocated(&p.faces)
                    + allocated(&p.keys)
                    + p.keys.iter().map(face_bytes).sum::<usize>()
                    + allocated(&p.paint)
                    + p.paint.iter().map(String::capacity).sum::<usize>()
            })
            .sum::<usize>()
}

fn face_bytes(face: &crate::family::FormFace) -> usize {
    match face {
        crate::family::FormFace::Cut { face, .. } => size_of::<crate::family::FormFace>() + face_bytes(face),
        _ => 0,
    }
}

fn allocated<T>(v: &Vec<T>) -> usize {
    size_of::<T>() * v.capacity()
}

type Families = BTreeMap<String, Family>;

#[derive(Default, Clone)]
pub(crate) struct Shapes(Arc<Mutex<Kept>>);

#[derive(Default)]
struct Kept {
    generations: Vec<Identity<Families>>,
    shapes: HashMap<(usize, Arc<Key>), (u64, Arc<Built>)>,
    used: BTreeMap<u64, (usize, Arc<Key>)>,
    clock: u64,
    bytes: usize,
}

const BUDGET: usize = 384 << 20;
const GENERATIONS: usize = 4;

pub(super) fn charge(key: &Key, built: &Built) -> usize {
    built.bytes + size_of::<Key>() + key.0.capacity() + key.1.capacity() + key.3.capacity()
}

impl Kept {
    fn generation(&mut self, families: &Shared<Families>) -> usize {
        if let Some(i) = self.generations.iter().position(|f| f.is_of(families)) {
            return i;
        }
        let i = self.generations.iter().position(|f| !f.alive()).unwrap_or(self.generations.len());
        if i < self.generations.len() {
            self.evict_generation(i);
            self.generations[i] = families.identity();
            return i;
        }
        if i == GENERATIONS {
            let i = self.used.first_key_value().map_or(0, |(_, (generation, _))| *generation);
            self.evict_generation(i);
            self.generations[i] = families.identity();
            return i;
        }
        self.generations.push(families.identity());
        i
    }

    fn evict_generation(&mut self, generation: usize) {
        self.shapes.retain(|(i, key), (used, built)| {
            if *i != generation {
                return true;
            }
            self.used.remove(used);
            self.bytes -= charge(key, built);
            false
        });
    }

    fn get(&mut self, families: &Shared<Families>, key: &Arc<Key>) -> Option<Arc<Built>> {
        let i = self.generations.iter().position(|f| f.is_of(families))?;
        let (used, built) = self.shapes.get_mut(&(i, Arc::clone(key)))?;
        self.used.remove(used);
        self.clock += 1;
        *used = self.clock;
        self.used.insert(*used, (i, Arc::clone(key)));
        Some(Arc::clone(built))
    }

    fn keep(&mut self, families: &Shared<Families>, key: Arc<Key>, built: Arc<Built>, budget: usize) -> Arc<Built> {
        if let Some(found) = self.get(families, &key) {
            return found;
        }
        let bytes = charge(&key, &built);
        if bytes > budget {
            return built;
        }
        let i = self.generation(families);
        while self.bytes + bytes > budget {
            let Some((_, oldest)) = self.used.pop_first() else { break };
            if let Some((_, built)) = self.shapes.remove(&oldest) {
                self.bytes -= charge(&oldest.1, &built);
            }
        }
        self.clock += 1;
        self.bytes += bytes;
        self.used.insert(self.clock, (i, Arc::clone(&key)));
        self.shapes.insert((i, key), (self.clock, Arc::clone(&built)));
        built
    }
}

impl Shapes {
    pub(super) fn one(&self, m: &Model, key: &Arc<Key>, c: &Component) -> Arc<Built> {
        if let Ok(mut kept) = self.0.lock()
            && let Some(shape) = kept.get(&m.families, key)
        {
            return shape;
        }
        #[cfg(test)]
        BUILDS.with(|n| n.set(n.get() + 1));
        let built = Arc::new(Built::new(m, c));
        self.0.lock().map_or_else(|_| Arc::clone(&built), |mut kept| kept.keep(&m.families, Arc::clone(key), Arc::clone(&built), budget()))
    }

    pub(super) fn prepare<'a>(
        &self,
        m: &Model,
        local: &mut HashMap<Arc<Key>, Arc<Built>>,
        entries: impl Iterator<Item = (&'a Arc<Key>, &'a Component)>,
    ) {
        let mut jobs = Vec::new();
        let mut missing = std::collections::HashSet::new();
        let mut cache = self.0.lock().ok();
        for (key, c) in entries {
            if local.contains_key(key) || missing.contains(key) {
                continue;
            }
            if let Some(built) = cache.as_mut().and_then(|kept| kept.get(&m.families, key)) {
                local.insert(Arc::clone(key), built);
            } else {
                missing.insert(Arc::clone(key));
                jobs.push((key, c));
            }
        }
        drop(cache);
        if jobs.is_empty() {
            return;
        }
        #[cfg(test)]
        BUILDS.with(|n| n.set(n.get() + jobs.len()));
        let built = build_jobs(&jobs, |&(_, c)| Arc::new(Built::new(m, c)));
        let mut cache = self.0.lock().ok();
        for ((key, _), built) in jobs.into_iter().zip(built) {
            let built = cache
                .as_mut()
                .map_or_else(|| Arc::clone(&built), |kept| kept.keep(&m.families, Arc::clone(key), Arc::clone(&built), budget()));
            local.insert(Arc::clone(key), built);
        }
    }
}

/// Join every job before propagating the first panic in model order.
fn build_jobs<T: Sync, R: Send>(jobs: &[T], make: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let checked = |job: &T| std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| make(job)));
    let built: Vec<_> = match (jobs.len() > 1).then(pool).flatten() {
        Some(pool) => pool.install(|| jobs.par_iter().map(checked).collect()),
        None => jobs.iter().map(checked).collect(),
    };
    built.into_iter().map(|b| b.unwrap_or_else(|p| std::panic::resume_unwind(p))).collect()
}

fn pool() -> Option<&'static rayon::ThreadPool> {
    static POOL: OnceLock<Option<rayon::ThreadPool>> = OnceLock::new();
    #[cfg(test)]
    if SERIAL.with(std::cell::Cell::get) {
        return None;
    }
    POOL.get_or_init(|| {
        let workers = std::thread::available_parallelism().map_or(1, usize::from).saturating_sub(1).clamp(1, 8);
        (workers > 1)
            .then(|| rayon::ThreadPoolBuilder::new().num_threads(workers).thread_name(|i| format!("plan-{i}")).build().ok())
            .flatten()
    })
    .as_ref()
}

#[cfg(test)]
pub(crate) fn with_budget<T>(budget: usize, draw: impl FnOnce() -> T) -> T {
    LIMIT.with(|limit| {
        let was = limit.replace(budget);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(draw));
        limit.set(was);
        result.unwrap_or_else(|p| std::panic::resume_unwind(p))
    })
}

fn budget() -> usize {
    #[cfg(test)]
    return LIMIT.with(std::cell::Cell::get);
    #[cfg(not(test))]
    BUDGET
}

#[cfg(test)]
thread_local! {
    static LIMIT: std::cell::Cell<usize> = const { std::cell::Cell::new(BUDGET) };
    pub(crate) static BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(crate) static SERIAL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Session;
    use crate::model::Element;
    use serde_json::json;

    #[test]
    fn component_shape_store_counts_spare_capacity_and_evicts_least_recently_used() {
        let mut s = Session::new();
        s.execute("component", &json!({"family": "Desk", "type": "1400 x 700", "at": [0, 0]})).unwrap();
        let c = s
            .model
            .elements
            .values()
            .find_map(|e| match e {
                Element::Component(c) => Some(c),
                _ => None,
            })
            .unwrap();
        let mut shape = Built::new(&s.model, c);
        let key = Arc::new(s.model.shape_key(c));
        assert!(shape.bytes > size_of::<Built>());
        let p = shape.pieces.first_mut().unwrap();
        let original = allocated(&p.tris);
        p.tris.reserve(p.tris.capacity() + 16);
        let spare = allocated(&p.tris) - original;
        assert!(spare > 0);
        let loops = allocated(&p.holes);
        let mut hole = Vec::with_capacity(31);
        hole.push(crate::geom::P2(0.0, 0.0));
        let hole_bytes = allocated(&hole);
        p.holes.push(hole);
        let nested = allocated(&p.holes) - loops + hole_bytes;
        assert_eq!(piece_bytes(&shape.pieces), shape.bytes + spare + nested);

        let built = Arc::new(shape);
        let mut cache = Kept::default();
        let other = |n: &str| Arc::new((key.0.clone(), n.into(), key.2, key.3.clone()));
        let b = other("B");
        let third = other("C");
        let budget = charge(&key, &built) + charge(&b, &built);
        cache.keep(&s.model.families, Arc::clone(&key), Arc::clone(&built), budget);
        cache.keep(&s.model.families, Arc::clone(&b), Arc::clone(&built), budget);
        assert!(cache.get(&s.model.families, &key).is_some());
        assert_eq!(charge(&b, &built), charge(&third, &built));
        cache.keep(&s.model.families, Arc::clone(&third), Arc::clone(&built), budget);
        assert!(cache.get(&s.model.families, &b).is_none());
        assert!(cache.get(&s.model.families, &third).is_some());
        assert!(cache.get(&s.model.families, &key).is_some());
        assert_eq!(cache.bytes, budget);
    }

    #[test]
    fn the_first_panicking_build_in_model_order_is_reported() {
        for serial in [true, false] {
            SERIAL.set(serial);
            let fail = std::panic::catch_unwind(|| {
                build_jobs(&[0_u32, 1, 2], |n| match n {
                    1 => panic!("first in order"),
                    2 => panic!("second in order"),
                    n => *n,
                })
            });
            assert_eq!(fail.unwrap_err().downcast_ref::<&str>(), Some(&"first in order"));
        }
        SERIAL.set(false);
    }
}
