//! Conservative, independently cached primitive bounds. These boxes are query data;
//! exact framing continues to use the original extreme points. Unknown geometry must
//! be retained by callers, never interpreted as empty or outside a query.
use std::collections::{BTreeMap, BTreeSet};

use crate::ids::{Id, Revision};
use crate::model::Model;
use crate::view3d::P3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Bounds {
    /// The id is absent from this model.
    Empty,
    /// Unsupported geometry, a missing definition, or non-finite arithmetic.
    Unknown,
    Box([P3; 2]),
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    pub hits: u64,
    pub built: u64,
    pub evicted: u64,
    pub entries: usize,
    /// Inline entries plus a conservative charge for both tree nodes. No model,
    /// strings, element objects, or old definition data are retained.
    pub retained_bytes: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    Other,
    Missing,
    Column { dimensions: [u64; 2], round: bool, profile: Option<crate::profiles::GeometryKey> },
    Run { dimensions: [u64; 2], round: bool, profile: Option<crate::profiles::GeometryKey> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Key {
    own: Option<Revision>,
    levels: [Option<Revision>; 2],
    shape: Shape,
    /// A component's own adaptive frames, hashed: its box follows its points, as the other component caches key on them. Of a
    /// run that follows the ground, its line.
    adaptive: Option<u64>,
    /// How thick the insulation round it is: a run's type's, a fitting's runs'.
    insulation: u64,
    /// What a column's or a beam's type is besides one section, and where it holds its segments, hashed.
    built_up: Option<u64>,
}

/// How thick the insulation round element `e` is, mm: 0, none.
fn insulation(m: &Model, e: &crate::model::Element) -> f64 {
    let own = match e {
        crate::model::Element::Component(c) => m.fitting_insulation(c).map(|(_, i)| i.thickness),
        _ => m.run_insulation(e).map(|i| i.thickness),
    };
    own.unwrap_or(0.0)
}

/// `x` as the key holds it.
fn hashed(x: &impl serde::Serialize) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    serde_json::to_string(x).unwrap_or_default().hash(&mut h);
    h.finish()
}

impl Key {
    pub(crate) fn of(m: &Model, id: Id) -> Self {
        let mut key =
            Self { own: m.elements.revision(id), levels: [None; 2], shape: Shape::Other, adaptive: None, insulation: 0, built_up: None };
        let Some(e) = m.elements.get(id) else { return key };
        key.insulation = insulation(m, e).to_bits();
        if m.is_built_up(e) {
            let tops = e.column().map(|c| c.segment_tops.iter().flatten().map(|t| t.level.map(|l| m.elevation(l))).collect::<Vec<_>>());
            key.built_up = Some(hashed(&(m.column_type(e), m.run_type(e), tops)));
        }
        if let Some(c) = e.column() {
            key.levels = [m.elements.revision(c.level), c.top_level.and_then(|id| m.elements.revision(id))];
            key.shape = m.column_type(e).map_or(Shape::Missing, |t| Shape::Column {
                dimensions: [t.width.to_bits(), t.depth.to_bits()],
                round: t.round,
                profile: t.profile.as_ref().map(|p| p.geometry_key()),
            });
        } else if let Some(r) = e.run() {
            key.levels[0] = m.elements.revision(r.level);
            // Following the ground, its box is its line's, which its ground moves.
            key.adaptive = r.follow.as_ref().map(|_| hashed(&crate::irrigation::follow::path(m, id, e)));
            key.shape = m.run_type(e).map_or(Shape::Missing, |t| Shape::Run {
                dimensions: {
                    let sec = m.run_section(r, t);
                    [sec.width.to_bits(), sec.depth.to_bits()]
                },
                round: m.run_section(r, t).round,
                profile: t.profile.as_ref().map(|p| p.geometry_key()),
            });
        } else if let crate::model::Element::Component(c) = e {
            key.levels[0] = m.elements.revision(c.level);
            key.adaptive = c.adaptive.as_ref().map(hashed);
        }
        key
    }
}

struct Entry {
    key: Key,
    value: Bounds,
    used: u64,
    family: Option<crate::shared::Identity<BTreeMap<String, crate::family::Family>>>,
}

/// Lazy per-id bounds with explicit byte-budgeted least-recently-used eviction.
/// A query validates only its own element, up to two levels, and its used type's
/// dimensions. Material colours do not invalidate boxes. Covers columns/footings,
/// straight runs and supported component envelopes. Component bounds conservatively
/// invalidate on any family-map edit without retaining its data. Unsupported
/// categories/forms return [`Bounds::Unknown`].
pub struct BoundsCache {
    budget: usize,
    clock: u64,
    entries: BTreeMap<Id, Entry>,
    order: BTreeSet<(u64, Id)>,
    stats: Stats,
}

// Charge the partially occupied roots once, as well as per-entry node slack. A
// single-entry tree still reserves slots for multiple inline keys/values.
const ENTRY_BYTES: usize = std::mem::size_of::<Entry>() + 512;
const ROOT_BYTES: usize = 12 * (std::mem::size_of::<Entry>() + std::mem::size_of::<Id>() + std::mem::size_of::<(u64, Id)>()) + 256;

impl Default for BoundsCache {
    fn default() -> Self {
        Self::new(16 * 1024 * 1024)
    }
}

impl BoundsCache {
    pub fn new(budget: usize) -> Self {
        Self { budget, clock: 0, entries: BTreeMap::new(), order: BTreeSet::new(), stats: Stats::default() }
    }

    pub fn stats(&self) -> Stats {
        self.stats
    }

    pub fn set_budget(&mut self, budget: usize) {
        self.budget = budget;
        self.trim();
    }

    pub fn clear(&mut self) {
        self.entries = BTreeMap::new();
        self.order = BTreeSet::new();
        self.stats.entries = 0;
        self.stats.retained_bytes = 0;
    }

    fn trim(&mut self) {
        while self.stats.retained_bytes > self.budget {
            let Some((_, id)) = self.order.pop_first() else { break };
            self.entries.remove(&id);
            self.stats.evicted += 1;
            self.stats.entries -= 1;
            self.stats.retained_bytes -= ENTRY_BYTES;
            if self.stats.entries == 0 {
                self.stats.retained_bytes -= ROOT_BYTES;
            }
        }
        if self.entries.is_empty() {
            self.entries = BTreeMap::new();
            self.order = BTreeSet::new();
        }
    }

    pub fn get(&mut self, m: &Model, id: Id) -> Bounds {
        let key = Key::of(m, id);
        let component = matches!(m.elements.get(id), Some(crate::model::Element::Component(_)));
        // Avoid generation aliasing even on an exhausted usage counter.
        if self.clock == u64::MAX {
            self.clear();
            self.clock = 0;
        }
        self.clock += 1;
        if let Some(entry) = self.entries.get_mut(&id) {
            self.order.remove(&(entry.used, id));
            let family_matches = match &entry.family {
                Some(identity) => component && identity.is_of(&m.families),
                None => !component,
            };
            if entry.key == key && family_matches {
                self.stats.hits += 1;
                entry.used = self.clock;
                self.order.insert((entry.used, id));
                return entry.value;
            }
        }
        self.stats.built += 1;
        let value = primitive(m, id);
        if self.budget >= ROOT_BYTES + ENTRY_BYTES {
            let family = component.then(|| m.families.identity());
            if self.entries.insert(id, Entry { key, value, used: self.clock, family }).is_none() {
                if self.stats.entries == 0 {
                    self.stats.retained_bytes += ROOT_BYTES;
                }
                self.stats.entries += 1;
                self.stats.retained_bytes += ENTRY_BYTES;
            }
            self.order.insert((self.clock, id));
            self.trim();
        }
        value
    }
}

pub(crate) fn primitive(m: &Model, id: Id) -> Bounds {
    let Some(e) = m.elements.get(id) else { return Bounds::Empty };
    // A family's is its own, which the key doesn't hold.
    if m.is_member_family(e) {
        return Bounds::Unknown;
    }
    if m.is_shaped(e) {
        let finish = m.member_sides(e).iter().map(|side| m.member_max_side_thickness(e, *side)).fold(0.0, f64::max);
        let corners = m.member_corners(e, finish);
        return if corners.is_empty() { Bounds::Unknown } else { padded(corners.into_iter()) };
    }
    if m.segment_count(e) > 1 && e.run().is_some() {
        let parts = m.member_parts(e);
        let boxes = parts.iter().map(|p| beam_box(m, p)).collect::<Option<Vec<_>>>();
        return boxes.map_or(Bounds::Unknown, |b| padded(b.into_iter().flatten()));
    }
    if let Some(c) = e.column() {
        let Some(t) = m.column_type(e) else { return Bounds::Unknown };
        if t.width <= 0.0 || (!t.round && t.depth <= 0.0) {
            return Bounds::Unknown;
        }
        // Attached, it depends on what it's attached to, which the key doesn't hold.
        if c.attach_top.is_some() || c.attach_base.is_some() {
            return Bounds::Unknown;
        }
        let (lo, hi) = m.column_span(e);
        // Match the slab's sums, including cancellation and overflow in its rise.
        let top = lo + (hi - lo);
        return padded(m.column_max_finished_outline(e).into_iter().flat_map(|p| [[p.0, p.1, lo], [p.0, p.1, top]]));
    }
    if let Some(r) = e.run() {
        if let Some(b) = crate::site::curb::Swept::of(m, e) {
            return padded(b.mesh().0.into_iter().flatten());
        }
        let Some(g) = m.run_geom(e) else { return Bounds::Unknown };
        let g = g.extended(r.start_extension.max(0.0), r.end_extension.max(0.0));
        if g.width <= 0.0 || g.depth <= 0.0 {
            return Bounds::Unknown;
        }
        // Its insulation's shell is round it, and a beam's finish at its thickest: the box
        // grows by twice the thickest side, which covers the asymmetry.
        let finish = crate::model::MemberSide::BEAM.iter().map(|side| m.member_max_side_thickness(e, *side)).fold(0.0, f64::max);
        let shell = 2.0 * insulation(m, e) + 2.0 * finish;
        let g = crate::runs::Geom { width: g.width + shell, depth: g.depth + shell, ..g };
        if let Some(path) = crate::irrigation::follow::path(m, id, e) {
            // Mitred at a fold, it reaches past its radius there: by no more than its radius again.
            return padded(path.into_iter().flat_map(|p| [p.map(|x| x - g.width), p.map(|x| x + g.width)]));
        }
        // Steel sections have upright ends, enclosed by prism(); plain round runs use tube().
        if g.round && m.run_type(e).is_some_and(|t| t.profile.is_none()) {
            // The exact same basis as tube(), but bound all angles without triangles.
            let d = crate::view3d::unit(crate::view3d::sub(g.b, g.a));
            let u = if g.vertical() { [1.0, 0.0, 0.0] } else { crate::view3d::unit([-d[1], d[0], 0.0]) };
            let v = crate::view3d::cross(d, u);
            let reach: P3 = std::array::from_fn(|i| (u[i].abs() + v[i].abs()) * (g.width / 2.0));
            return padded(
                [g.a, g.b].into_iter().flat_map(|p| [std::array::from_fn(|i| p[i] - reach[i]), std::array::from_fn(|i| p[i] + reach[i])]),
            );
        }
        let (ring, bottom, top) = g.prism();
        return padded(ring.into_iter().flat_map(|p| [[p.0, p.1, bottom.at(p)], [p.0, p.1, top.at(p)]]));
    }
    if let crate::model::Element::Component(c) = e {
        let Some(family) = m.families.get(&c.family) else { return Bounds::Unknown };
        let Ok(values) = m.component_values(family, c) else { return Bounds::Unknown };
        // An adaptive family's geometry is where its instance's points put it: the box of what it builds there.
        let local = match family.adaptive {
            Some(_) => family.pieces_at(&values, c.adaptive.as_ref()).ok().and_then(|pieces| {
                match padded(pieces.iter().flat_map(|p| p.tris.iter().flatten().copied())) {
                    Bounds::Box(b) => Some(b),
                    _ => None,
                }
            }),
            None => family.conservative_bounds(&values),
        };
        let Some([lo, hi]) = local else { return Bounds::Unknown };
        // A corner of an insulated fitting's shell stands off its body by no more than twice the thickness.
        let shell = 2.0 * insulation(m, e);
        return place_component(m, c, [lo.map(|x| x - shell), hi.map(|x| x + shell)]);
    }
    Bounds::Unknown
}

/// The corners of a box round part `e` of a beam, its finish with it.
fn beam_box(m: &Model, e: &crate::model::Element) -> Option<Vec<P3>> {
    let (r, g) = (e.run()?, m.run_geom(e)?);
    let g = g.extended(r.start_extension.max(0.0), r.end_extension.max(0.0));
    let finish = crate::model::MemberSide::BEAM.iter().map(|side| m.member_max_side_thickness(e, *side)).fold(0.0, f64::max);
    let g = crate::runs::Geom { width: g.width + 2.0 * finish, depth: g.depth + 2.0 * finish, ..g };
    let (ring, bottom, top) = g.prism();
    Some(ring.into_iter().flat_map(|p| [[p.0, p.1, bottom.at(p)], [p.0, p.1, top.at(p)]]).collect())
}

pub(crate) fn place_component(m: &Model, c: &crate::model::Component, bounds: [P3; 2]) -> Bounds {
    place_box(&m.component_placement(c), bounds, c.mirrored)
}

pub(crate) fn place_box(placed: &crate::hosting::Placement, bounds: [P3; 2], mirrored: bool) -> Bounds {
    padded((0..8).map(|k| {
        let [x, y, z] = [bounds[k & 1][0], bounds[(k >> 1) & 1][1], bounds[(k >> 2) & 1][2]];
        placed.place([x, if mirrored { -y } else { y }, z])
    }))
}

pub(crate) fn padded(points: impl Iterator<Item = P3>) -> Bounds {
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in points {
        if !p.iter().all(|v| v.is_finite()) {
            return Bounds::Unknown;
        }
        for i in 0..3 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    }
    for i in 0..3 {
        let margin = 32.0 * f64::EPSILON * lo[i].abs().max(hi[i].abs()) + 1e-9;
        lo[i] -= margin;
        hi[i] += margin;
    }
    if lo.iter().chain(&hi).all(|v| v.is_finite()) { Bounds::Box([lo, hi]) } else { Bounds::Unknown }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::P2;
    use crate::model::{Column, ColumnType, Element, Justify, Run, RunType};

    fn encloses_solids(m: &Model, id: Id) {
        let Bounds::Box([lo, hi]) = BoundsCache::default().get(m, id) else { panic!("finite primitive bounds") };
        let corners: Vec<_> = crate::view3d::solids(m).iter().filter(|s| s.owner() == id).flat_map(|s| s.corners()).collect();
        assert!(!corners.is_empty());
        for p in corners {
            for i in 0..3 {
                assert!(lo[i] <= p[i] && p[i] <= hi[i], "{p:?} outside {lo:?}..{hi:?}");
            }
        }
    }

    #[test]
    fn primitive_boxes_enclose_fresh_solid_corners_without_tessellating() {
        let mut m = Model::new("Bounds oracle");
        let level = m.guid(100000);
        let id = 200000;
        for round in [false, true] {
            m.types.column.insert(
                "Probe".into(),
                ColumnType { width: 600.0, depth: 250.0, round, profile: None, material: String::new(), ..Default::default() },
            );
            for angle in [0.0, 17.0, 90.0, -225.0] {
                for at in [P2(0.0, 0.0), P2(1e9, -1e9)] {
                    m.elements.insert(
                        id,
                        Element::Column(Column {
                            imported: None,
                            type_name: "Probe".into(),
                            level,
                            at,
                            angle,
                            top_level: None,
                            height: 3200.0,
                            base_offset: -300.0,
                            top_offset: 0.0,
                            attach_top: None,
                            attach_base: None,
                            params: Default::default(),
                            room_bounding: true,
                            compositions: Vec::new(),
                            segment_tops: Vec::new(),
                            segment: None,
                            slant: Default::default(),
                        }),
                    );
                    encloses_solids(&m, id);
                }
            }
            m.types.runs.entry("pipe".into()).or_default().insert(
                "Probe".into(),
                RunType {
                    routing: None,
                    width: 400.0,
                    depth: 180.0,
                    round,
                    material: String::new(),
                    profile: None,
                    clear_section: None,
                    system: String::new(),
                    insulation: None,
                    lift: 0.0,
                    drip: None,
                    ..Default::default()
                },
            );
            for end in [P2(1000.0, 0.0), P2(-1000.0, 370.0), P2(0.0, 0.0), P2(0.5, 0.0), P2(1.01, 0.0)] {
                for end_offset in [Some(10000.0), Some(-400.0), None] {
                    for justify in [Justify::Centre, Justify::Top, Justify::Bottom] {
                        m.elements.insert(
                            id,
                            Element::Pipe(Run {
                                curb: None,
                                size: None,
                                roll: 0.0,
                                slope_arrow: true,
                                follow: None,
                                drip: None,
                                imported: None,
                                type_name: "Probe".into(),
                                level,
                                start: P2(0.0, 0.0),
                                end,
                                offset: 100.0,
                                end_offset,
                                start_extension: 0.0,
                                end_extension: 0.0,
                                justify,
                                join: true,
                                system: String::new(),
                                params: Default::default(),
                                compositions: Vec::new(),
                                segment: None,
                                curve: Default::default(),
                            }),
                        );
                        encloses_solids(&m, id);
                    }
                }
            }
        }
    }

    #[test]
    fn nonfinite_bounds_and_counter_exhaustion_remain_conservative() {
        assert_eq!(padded([[f64::NAN, 0.0, 0.0]].into_iter()), Bounds::Unknown);
        assert_eq!(padded([[f64::MAX; 3]].into_iter()), Bounds::Unknown);
        assert_eq!(padded([].into_iter()), Bounds::Unknown);
        let m = Model::new("Counter wrap");
        let mut cache = BoundsCache::default();
        assert_eq!(cache.get(&m, 42), Bounds::Empty);
        cache.clock = u64::MAX;
        assert_eq!(cache.get(&m, 42), Bounds::Empty);
        assert_eq!(cache.stats().entries, 1);
        assert_eq!(cache.stats().hits, 0);
        assert_eq!(cache.stats().built, 2);
    }
}
