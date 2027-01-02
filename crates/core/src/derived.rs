//! What a model's elements point at, looked up the other way, and its walls and dimensions: kept with each model, and brought up to date from the model
//! it was copied from by what changed since ([`Elements::changed_since`]), not found again among every element.
//!
//! A model holds its [`Lookup`] once something asked for it, for the state its elements are in. A copy of the model (what
//! a command changes) starts from that one: the first time it is asked for, the elements the command touched have their
//! references taken out and put in again. Each part is held in chunks behind `Arc`s, as the elements are, so the copy
//! shares what didn't change. Where the change can't be followed (a sweep through every element, another model's
//! elements) it is built again.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::sync::{Arc, Mutex};

use crate::ids::{Elements, Guid, Id};
use crate::model::Element;

mod creepers;
mod roofs;

pub use roofs::RoofPrism;

const SHIFT: u32 = 10;

fn bucket(g: &Guid) -> u16 {
    (g.as_u128() >> 116) as u16
}

/// The references of a model's elements, both ways, and its walls.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lookup {
    /// Each element's references, by chunk of ids.
    refs: BTreeMap<Id, Arc<BTreeMap<Id, Vec<Guid>>>>,
    /// What points at each GUID, by bucket of GUIDs.
    referrers: BTreeMap<u16, Arc<HashMap<Guid, BTreeSet<Id>>>>,
    /// The walls.
    walls: Arc<BTreeSet<Id>>,
    /// The dimensions.
    dimensions: Arc<BTreeSet<Id>>,
    /// The elements whose pattern is locked to something ([`crate::fills::lock`]).
    pattern_locked: Arc<BTreeSet<Id>>,
    /// The hangers that hold something: components that say what (`Component::hangs`).
    hangers: Arc<BTreeSet<Id>>,
    /// The grids.
    grids: Arc<BTreeSet<Id>>,
    /// Each plan tile's walls, by band of height: those whose location line's box reaches into it (an arc's, its circle's)
    /// and whose heights reach the band. A wall whose heights the lookup doesn't know (one attached to what's over or
    /// under it) is in band [`ANY`] of its tiles.
    /// (A tile's bands behind one `Arc` and each band's walls behind another, so a copy shares all but what an edit touched.)
    tiles: BTreeMap<(i64, i64), Arc<Bands>>,
    /// Each wall's tiles and bands, `[x0, y0, x1, y1, b0, b1]`; or none, a wall in no tile (too long for them, or not finite).
    tiled: Arc<BTreeMap<Id, Option<[i64; 6]>>>,
    /// The walls in no tile: a candidate everywhere.
    everywhere: Arc<BTreeSet<Id>>,
    /// The tiled walls by band of height, wherever they are in plan (band [`ANY`]: those whose heights aren't known).
    bands: BTreeMap<i64, Arc<BTreeSet<Id>>>,
    /// The elements of the kinds a project has few of ([`RARE`]), by category.
    rare: BTreeMap<&'static str, Arc<BTreeSet<Id>>>,
    /// The elements phased, or in a design option: with a value of a name [`crate::phasing::reserved`] keeps.
    phased: Arc<BTreeSet<Id>>,
    /// The floors with a composition of their own in some phase.
    composed: Arc<BTreeSet<Id>>,
    /// The levels: walls' heights are of them, so when one changes the lookup is made again.
    levels: Arc<BTreeSet<Id>>,
    /// Runs and columns by [`Group`], each group by band of the heights the elements' own values give.
    heights: BTreeMap<Arc<Group>, Arc<Bands>>,
    /// Each banded element's group and bands, by chunk of ids.
    banded: BTreeMap<Id, Arc<Banded>>,
    /// What a plan finds no other way: the elements of the kinds it looks for among all of them (grids, floors, roofs,
    /// stairs, sections…), and the runs too steep to band or that follow the ground.
    other: Arc<BTreeSet<Id>>,
    /// Components by their level and the plan tile of the point they stand on (tile [`ANY`] for a point that isn't finite):
    /// what a dimension's point asks of a storey's components, which was every element of the project.
    placed: BTreeMap<Placed, Arc<BTreeSet<Id>>>,
    /// Each component's key in [`Lookup::placed`], by chunk of ids.
    placed_at: BTreeMap<Id, Arc<BTreeMap<Id, Placed>>>,
}

/// What a banded element's heights share with the others of its group beside its own values.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Group {
    Run {
        category: &'static str,
        type_name: String,
    },
    /// The columns or the structural columns: their heights are their own (what they're attached to, band [`ANY`]).
    Column {
        category: &'static str,
    },
}

/// How much steeper than its plan length a run may be and be banded: its section adds at most twice its depth over and
/// under its ends (`runs::Geom::half`, and its justification).
const STEEP: f64 = 2.0;

/// The kinds a plan finds by height, by view, by level or by host, or never shows, not in [`Lookup::other`].
fn found_otherwise(e: &Element) -> bool {
    matches!(
        e,
        Element::Wall(_)
            | Element::Door(_)
            | Element::Window(_)
            | Element::Component(_)
            | Element::Room(_)
            | Element::RoomSeparator(_)
            | Element::PropertyLine(_)
            | Element::PlantingArea(_)
            | Element::Hedge(_)
            | Element::Creeper(_)
            | Element::Ceiling(_)
            | Element::Text(_)
            | Element::DetailLine(_)
            | Element::FilledRegion(_)
            | Element::Dimension(_)
            | Element::Spot(_)
            | Element::NorthArrow(_)
            | Element::DetailGroup(_)
            | Element::ModelGroup(_)
            | Element::RepeatingDetail(_)
            | Element::Column(_)
            | Element::StructuralColumn(_)
            | Element::FramingSystem(_)
            | Element::Tag(_)
            // A 3D view's own, and what no view draws: no plan shows them.
            | Element::Dimension3D(_)
            | Element::Part(_)
    )
}

/// A level's elevation as `elements` place it: as `Model::elevation` gives it, 0 for what isn't a level.
fn elevation_in(elements: &Elements, level: Guid) -> f64 {
    match elements.get(level) {
        Some(Element::Level(l)) => l.elevation,
        _ => 0.0,
    }
}

/// The group and own heights of an element banded by height; none for another, or a run too steep.
fn banding(elements: &Elements, e: &Element) -> Option<(Group, f64, f64)> {
    if let Some(col) = e.column() {
        let group = Group::Column { category: e.category() };
        // Attached to what's over or under it, its heights are that's: in band `ANY`.
        if col.attach_base.is_some() || col.attach_top.is_some() {
            return Some((group, f64::NAN, f64::NAN));
        }
        // As `Model::column_own_base` and `Model::column_own_top` find them.
        let base = elevation_in(elements, col.level) + col.base_offset;
        let top = col.top_level.map_or(base + col.height, |t| elevation_in(elements, t) + col.top_offset);
        return Some((group, base, top));
    }
    if let Element::FramingMember(mb) = e {
        // Members of every section and role share a group: their own heights are checked in plan.
        let (lo, hi) = (mb.start[2].min(mb.end[2]), mb.start[2].max(mb.end[2]));
        return Some((Group::Run { category: "structuralframing", type_name: String::new() }, lo, hi));
    }
    let r = e.run()?;
    // Following the ground, its heights are the ground's: not banded, looked at wherever heights are asked.
    if r.follow.is_some() {
        return None;
    }
    let base = elevation_in(elements, r.level);
    let (mut z0, mut z1) = (base + r.offset, base + r.end_offset.unwrap_or(r.offset));
    // A curb with a line of its own reaches as high and as low as its bends do.
    if let Some(l) = &r.curb {
        let zs = l.bends.iter().map(|p| z0 + p[2]).chain([z0, z1]);
        let (lo, hi) = zs.fold((z0, z0), |(lo, hi), z| (lo.min(z), hi.max(z)));
        return Some((Group::Run { category: e.category(), type_name: r.type_name.clone() }, lo, hi));
    }
    let plan = r.start.dist(r.end);
    let len = (z1 - z0).hypot(plan);
    if plan > crate::model::TOL && len / plan > STEEP {
        return None;
    }
    if len > crate::model::TOL && (r.start_extension != 0.0 || r.end_extension != 0.0) {
        let dz = (z1 - z0) / len;
        let a = z0 - dz * r.start_extension.max(0.0);
        let b = z1 + dz * r.end_extension.max(0.0);
        z0 = z0.min(a).min(b);
        z1 = z1.max(a).max(b);
    }
    Some((Group::Run { category: e.category(), type_name: r.type_name.clone() }, z0.min(z1), z0.max(z1)))
}

/// The most bands one element is kept in; past that, in [`ANY`].
const MAX_BANDS: i64 = 64;

/// The categories a project has few elements of (a column to a hundred others), which views, checks and rooms look for
/// among all of them: kept by kind. Its views, sheets and viewports among them: a drawing set of a thousand sheets is a
/// thousandth of a million elements.
pub const RARE: &[&str] = &[
    "refplane",
    "toposolid",
    // Areas and the lines that bound them: a house has tens, a tower a few to a storey.
    "area",
    "arealine",
    // Roofs: a fascia's ends look for the same fascia on any roof.
    "roof",
    // Soffits: each command looks for the ones whose lines are locked to what it changed.
    "soffit",
    // Downspouts: each command looks for the ones on what it changed.
    "downspout",
    // Floors: what hangs from the structure looks for the one over it (`hangers.rs`), a few to a storey.
    "floor",
    // Trusses: each command looks for the ones its roof left with no room.
    "truss",
    // Steel connections: each command looks for the ones on what it changed.
    "connection",
    "pointcloud",
    "cadimport",
    "image",
    "mass",
    "link",
    "column",
    "structuralcolumn",
    "framingsystem",
    "shaft",
    "sheet",
    "viewport",
    "planview",
    "scopebox",
    "dormercut",
    "section",
    "elevation",
    "detail",
    "drafting",
    "schedule",
    "panelschedule",
    "rebardetail",
    "columnschedule",
    "view3d",
    "stair",
    // A storey's ceilings, which a stair's headroom is measured to.
    "ceiling",
    "modelgroup",
    "array",
    "detailgroup",
    // Footings under walls, which a command that moves a wall takes along (`glue::footings_of`): a few hundred at most.
    "stripfooting",
    // Circuits, held to each other after every command (`electrical::check_circuits`): a few hundred to a board's thousands.
    "circuit",
    // Legends, tables and note blocks, and framing members (a framed house's thousands): what the Project Browser lists on
    // every frame.
    "table",
    "structuralframing",
    // Revision clouds, which each sheet's title block looks through for its revisions.
    crate::revisions::CLOUD,
];

/// The categories of a drawing set: views, sheets and what places a view on a sheet. Their names and numbers are kept
/// apart, and a view goes on one sheet, so they are checked together ([`crate::model::Model::check_changed`]).
pub const DRAWING_SET: &[&str] = &[
    "sheet",
    "viewport",
    "planview",
    "section",
    "elevation",
    "detail",
    "drafting",
    "schedule",
    "panelschedule",
    "rebardetail",
    "columnschedule",
    "view3d",
];

/// A component's level and the plan tile it stands in ([`Lookup::components_near`]).
type Placed = (Guid, i64, i64);

/// Banded elements' groups and bands, by id.
type Banded = BTreeMap<Id, (Arc<Group>, [i64; 2])>;

/// A tile's walls by band of height.
type Bands = BTreeMap<i64, Arc<BTreeSet<Id>>>;

/// Plan tiles, mm on a side, and the most one wall goes in.
const TILE: f64 = 6000.0;
const MAX_TILES: i64 = 4096;

fn tile(v: f64) -> i64 {
    (v / TILE).floor() as i64
}

/// Bands of height, mm, and the band of walls whose heights aren't known, which every height reaches.
pub(crate) const BAND: f64 = 1000.0;
const ANY: i64 = i64::MIN;

/// The bands from `lo` to `hi`, either way up: `[ANY, ANY]` where they aren't finite numbers, or when tiles × bands would
/// be more than `MAX_TILES`. Heights overlap only strictly ([`crate::walls::stacked`]), so a top on a band's bottom
/// doesn't reach into it; two spans that overlap share a band (one of no height, the band it is in).
fn bands_of(lo: f64, hi: f64, tiles: i64) -> [i64; 2] {
    let (lo, hi) = (lo.min(hi), lo.max(hi));
    if !(lo.is_finite() && hi.is_finite() && lo.abs() < 1e12 && hi.abs() < 1e12) {
        return [ANY, ANY];
    }
    let b0 = (lo / BAND).floor() as i64;
    let b = [b0, ((hi / BAND).ceil() as i64 - 1).max(b0)];
    if (b[1] - b[0] + 1).saturating_mul(tiles) > MAX_TILES { [ANY, ANY] } else { b }
}

/// Wall `w`'s heights, as `elements` place its levels, where they are its own: not attached to what's over or under it.
fn own_heights(elements: &Elements, w: &crate::model::Wall) -> Option<(f64, f64)> {
    if w.attach_base.is_some() || w.attach_top.is_some() {
        return None;
    }
    // As `Model::own_base` and `Model::own_top` find them.
    let elevation = |g: Guid| match elements.get(g) {
        Some(Element::Level(l)) => l.elevation,
        _ => 0.0,
    };
    let base = elevation(w.level) + w.base_offset;
    Some((base, w.top_level.map_or(base + w.height, |t| elevation(t) + w.top_offset)))
}

/// The tiles a box `[x0, y0, x1, y1]` reaches, if it's of finite numbers and not too big for them.
fn tiles_of(b: [f64; 4]) -> Option<[i64; 4]> {
    if !b.iter().all(|v| v.is_finite() && v.abs() < 1e12) {
        return None;
    }
    let t = [tile(b[0]), tile(b[1]), tile(b[2]), tile(b[3])];
    ((t[2] - t[0] + 1).saturating_mul(t[3] - t[1] + 1) <= MAX_TILES).then_some(t)
}

/// A wall's location line's box: its ends', or an arc's circle's.
pub(crate) fn axis_box(w: &crate::model::Wall) -> [f64; 4] {
    match crate::walls::Axis::of(w).arc() {
        Some((c, r, _, _)) => [c.0 - r, c.1 - r, c.0 + r, c.1 + r],
        None => [w.start.0.min(w.end.0), w.start.1.min(w.end.1), w.start.0.max(w.end.0), w.start.1.max(w.end.1)],
    }
}

/// Whether element `e` has a composition of its own in some phase ([`crate::phasing::compositions`]).
pub(crate) fn composed(e: &Element) -> bool {
    !crate::phasing::compositions(e).is_empty()
}

impl Lookup {
    /// Of every element of `elements`.
    pub fn of(elements: &Elements) -> Lookup {
        let mut l = Lookup::default();
        for (&id, e) in elements {
            l.put(id, e, elements);
        }
        l
    }

    /// This one, of the elements `before` was of, brought up to `elements` where `ids` changed.
    fn updated(&self, elements: &Elements, ids: &BTreeSet<Id>) -> Lookup {
        if ids.iter().any(|id| self.levels.contains(id) || matches!(elements.get(*id), Some(Element::Level(_)))) {
            return Lookup::of(elements);
        }
        let mut l = self.clone();
        for &id in ids {
            l.take(id);
            if let Some(e) = elements.get(id) {
                l.put(id, e, elements);
            }
        }
        l
    }

    fn put(&mut self, id: Id, e: &Element, elements: &Elements) {
        let refs = e.refs();
        for g in &refs {
            Arc::make_mut(self.referrers.entry(bucket(g)).or_default()).entry(*g).or_default().insert(id);
        }
        if !refs.is_empty() {
            Arc::make_mut(self.refs.entry(id >> SHIFT).or_default()).insert(id, refs);
        }
        match e {
            Element::Wall(w) => {
                Arc::make_mut(&mut self.walls).insert(id);
                let t = tiles_of(axis_box(w)).map(|[x0, y0, x1, y1]| {
                    let tiles = (x1 - x0 + 1) * (y1 - y0 + 1);
                    let [b0, b1] = own_heights(elements, w).map_or([ANY, ANY], |(lo, hi)| bands_of(lo, hi, tiles));
                    [x0, y0, x1, y1, b0, b1]
                });
                if let Some([x0, y0, x1, y1, b0, b1]) = t {
                    for b in b0..=b1 {
                        Arc::make_mut(self.bands.entry(b).or_default()).insert(id);
                    }
                    for x in x0..=x1 {
                        for y in y0..=y1 {
                            for b in b0..=b1 {
                                let bands = Arc::make_mut(self.tiles.entry((x, y)).or_default());
                                Arc::make_mut(bands.entry(b).or_default()).insert(id);
                            }
                        }
                    }
                }
                if t.is_none() {
                    Arc::make_mut(&mut self.everywhere).insert(id);
                }
                Arc::make_mut(&mut self.tiled).insert(id, t);
            }
            Element::Level(_) => {
                Arc::make_mut(&mut self.levels).insert(id);
            }
            Element::Dimension(_) => {
                Arc::make_mut(&mut self.dimensions).insert(id);
            }
            Element::Grid(_) => {
                Arc::make_mut(&mut self.grids).insert(id);
            }
            _ => {}
        }
        if crate::fills::lock::locked(e) {
            Arc::make_mut(&mut self.pattern_locked).insert(id);
        }
        if let Some(cat) = RARE.iter().find(|c| **c == e.category()) {
            Arc::make_mut(self.rare.entry(cat).or_default()).insert(id);
        }
        match banding(elements, e) {
            Some((group, lo, hi)) => {
                let [b0, b1] = bands_of(lo, hi, 1);
                let b = if b0 != ANY && b1 - b0 >= MAX_BANDS { [ANY, ANY] } else { [b0, b1] };
                let group = match self.heights.get_key_value(&group) {
                    Some((g, _)) => Arc::clone(g),
                    None => Arc::new(group),
                };
                let bands = Arc::make_mut(self.heights.entry(Arc::clone(&group)).or_default());
                for band in if b[0] == ANY { ANY..=ANY } else { b[0]..=b[1] } {
                    Arc::make_mut(bands.entry(band).or_default()).insert(id);
                }
                Arc::make_mut(self.banded.entry(id >> SHIFT).or_default()).insert(id, (group, b));
            }
            None if !found_otherwise(e) => {
                Arc::make_mut(&mut self.other).insert(id);
            }
            None => {}
        }
        if e.params().is_some_and(|p| p.keys().any(|k| crate::phasing::reserved(k))) {
            Arc::make_mut(&mut self.phased).insert(id);
        }
        if composed(e) {
            Arc::make_mut(&mut self.composed).insert(id);
        }
        if let Element::Component(c) = e {
            if c.hangs.is_some() {
                Arc::make_mut(&mut self.hangers).insert(id);
            }
            let key = match (c.at.0.is_finite() && c.at.0.abs() < 1e12, c.at.1.is_finite() && c.at.1.abs() < 1e12) {
                (true, true) => (c.level, tile(c.at.0), tile(c.at.1)),
                _ => (c.level, ANY, ANY),
            };
            Arc::make_mut(self.placed.entry(key).or_default()).insert(id);
            Arc::make_mut(self.placed_at.entry(id >> SHIFT).or_default()).insert(id, key);
        }
    }

    fn take(&mut self, id: Id) {
        for set in self.rare.values_mut() {
            if set.contains(&id) {
                Arc::make_mut(set).remove(&id);
            }
        }
        self.rare.retain(|_, set| !set.is_empty());
        if let Some(chunk) = self.banded.get_mut(&(id >> SHIFT))
            && chunk.contains_key(&id)
        {
            if let Some((group, b)) = Arc::make_mut(chunk).remove(&id)
                && let Some(bands) = self.heights.get_mut(&group)
            {
                let bands_now = Arc::make_mut(bands);
                for band in if b[0] == ANY { ANY..=ANY } else { b[0]..=b[1] } {
                    if let Some(set) = bands_now.get_mut(&band) {
                        Arc::make_mut(set).remove(&id);
                        if set.is_empty() {
                            bands_now.remove(&band);
                        }
                    }
                }
                if bands_now.is_empty() {
                    self.heights.remove(&group);
                }
            }
            if chunk.is_empty() {
                self.banded.remove(&(id >> SHIFT));
            }
        }
        if let Some(chunk) = self.placed_at.get_mut(&(id >> SHIFT))
            && chunk.contains_key(&id)
        {
            if let Some(key) = Arc::make_mut(chunk).remove(&id)
                && let Some(set) = self.placed.get_mut(&key)
            {
                Arc::make_mut(set).remove(&id);
                if set.is_empty() {
                    self.placed.remove(&key);
                }
            }
            if chunk.is_empty() {
                self.placed_at.remove(&(id >> SHIFT));
            }
        }
        for set in [
            &mut self.walls,
            &mut self.dimensions,
            &mut self.pattern_locked,
            &mut self.hangers,
            &mut self.grids,
            &mut self.everywhere,
            &mut self.levels,
            &mut self.phased,
            &mut self.composed,
            &mut self.other,
        ] {
            if set.contains(&id) {
                Arc::make_mut(set).remove(&id);
            }
        }
        if self.tiled.contains_key(&id)
            && let Some(Some([x0, y0, x1, y1, b0, b1])) = Arc::make_mut(&mut self.tiled).remove(&id)
        {
            for b in b0..=b1 {
                if let Some(set) = self.bands.get_mut(&b) {
                    Arc::make_mut(set).remove(&id);
                    if set.is_empty() {
                        self.bands.remove(&b);
                    }
                }
            }
            for x in x0..=x1 {
                for y in y0..=y1 {
                    let Some(bands) = self.tiles.get_mut(&(x, y)) else { continue };
                    let bands_now = Arc::make_mut(bands);
                    for b in b0..=b1 {
                        if let Some(set) = bands_now.get_mut(&b) {
                            Arc::make_mut(set).remove(&id);
                            if set.is_empty() {
                                bands_now.remove(&b);
                            }
                        }
                    }
                    if bands_now.is_empty() {
                        self.tiles.remove(&(x, y));
                    }
                }
            }
        }
        let Some(chunk) = self.refs.get_mut(&(id >> SHIFT)) else { return };
        if !chunk.contains_key(&id) {
            return;
        }
        let refs = Arc::make_mut(chunk).remove(&id).unwrap_or_default();
        if chunk.is_empty() {
            self.refs.remove(&(id >> SHIFT));
        }
        for g in refs {
            if let Some(b) = self.referrers.get_mut(&bucket(&g)) {
                let b = Arc::make_mut(b);
                if let Some(set) = b.get_mut(&g) {
                    set.remove(&id);
                    if set.is_empty() {
                        b.remove(&g);
                    }
                }
                if b.is_empty() {
                    self.referrers.remove(&bucket(&g));
                }
            }
        }
    }

    /// The elements that point at `g`, by id.
    pub fn referrers(&self, g: &Guid) -> impl Iterator<Item = Id> + '_ {
        self.referrers.get(&bucket(g)).and_then(|b| b.get(g)).into_iter().flat_map(|s| s.iter().copied())
    }

    /// The walls, by id.
    pub fn walls(&self) -> impl Iterator<Item = Id> + '_ {
        self.walls.iter().copied()
    }

    /// The walls whose location lines, grown by `grow` mm, may reach into the box `[x0, y0, x1, y1]`, by id: every one
    /// that does, and others near. Where the box is too big for tiles, every wall.
    pub fn walls_near(&self, b: [f64; 4], grow: f64) -> BTreeSet<Id> {
        self.walls_near_any(&[b], grow)
    }

    /// [`Lookup::walls_near`] any of `boxes`: each tile's walls taken once.
    pub fn walls_near_any(&self, boxes: &[[f64; 4]], grow: f64) -> BTreeSet<Id> {
        let at: Vec<_> = boxes.iter().map(|b| (*b, f64::NEG_INFINITY, f64::INFINITY)).collect();
        self.walls_near_at(&at, grow)
    }

    /// [`Lookup::walls_near_any`] of boxes `(plan box, lo, hi)` that span heights `lo` to `hi`: the walls near one of them in
    /// plan whose heights may overlap its own. Every wall [`crate::walls::stacked`] with one and near it is among them.
    pub fn walls_near_at(&self, boxes: &[([f64; 4], f64, f64)], grow: f64) -> BTreeSet<Id> {
        // Each tile, with the bands asked of it (none: all of them).
        let mut tiles: BTreeMap<(i64, i64), Option<BTreeSet<i64>>> = BTreeMap::new();
        for (b, lo, hi) in boxes {
            let Some([x0, y0, x1, y1]) = tiles_of([b[0] - grow, b[1] - grow, b[2] + grow, b[3] + grow]) else {
                return self.walls.iter().copied().collect();
            };
            let [b0, b1] = bands_of(*lo, *hi, 1);
            for x in x0..=x1 {
                for y in y0..=y1 {
                    let bands = tiles.entry((x, y)).or_insert_with(|| Some(BTreeSet::new()));
                    match bands {
                        Some(set) if b0 != ANY => set.extend(b0..=b1),
                        _ => *bands = None,
                    }
                }
            }
        }
        let mut out: BTreeSet<Id> = self.everywhere.iter().copied().collect();
        for (t, asked) in tiles {
            let Some(bands) = self.tiles.get(&t) else { continue };
            match asked {
                Some(asked) => {
                    for b in std::iter::once(ANY).chain(asked) {
                        if let Some(set) = bands.get(&b) {
                            out.extend(set.iter().copied());
                        }
                    }
                }
                None => bands.values().for_each(|set| out.extend(set.iter().copied())),
            }
        }
        out
    }

    /// The walls whose heights may reach height `z`, wherever they are, by id: every wall that spans it, and others.
    pub fn walls_at(&self, z: f64) -> BTreeSet<Id> {
        let [b, _] = bands_of(z, z, 1);
        let mut out: BTreeSet<Id> = self.everywhere.iter().copied().collect();
        if b == ANY {
            out.extend(self.walls.iter().copied());
            return out;
        }
        for band in [ANY, b] {
            if let Some(set) = self.bands.get(&band) {
                out.extend(set.iter().copied());
            }
        }
        out
    }

    /// The elements whose pattern is locked to something, by id.
    pub fn pattern_locked(&self) -> impl Iterator<Item = Id> + '_ {
        self.pattern_locked.iter().copied()
    }

    /// The dimensions, by id.
    pub fn dimensions(&self) -> impl Iterator<Item = Id> + '_ {
        self.dimensions.iter().copied()
    }

    /// The hangers that hold something, by id.
    pub fn hangers(&self) -> impl Iterator<Item = Id> + '_ {
        self.hangers.iter().copied()
    }

    /// The elements of category `cat`, one of [`RARE`], by id; none of another.
    pub fn rare(&self, cat: &str) -> impl Iterator<Item = Id> + '_ {
        self.rare.get(cat).into_iter().flat_map(|s| s.iter().copied())
    }

    /// The elements with a composition of their own in some phase, by id.
    pub fn composed(&self) -> impl Iterator<Item = Id> + '_ {
        self.composed.iter().copied()
    }

    /// Whether an element is phased or in a design option.
    pub fn any_phased(&self) -> bool {
        !self.phased.is_empty()
    }

    /// The groups of elements banded by height ([`Group`]), each with one of its elements.
    pub fn groups(&self) -> impl Iterator<Item = (&Group, Id)> + '_ {
        self.heights.iter().filter_map(|(g, bands)| Some((g.as_ref(), *bands.values().next()?.iter().next()?)))
    }

    /// The elements of group `g` whose own heights may reach from `lo` to `hi` (mm, either way up), by id: every one
    /// that does, and others near. Not finite, every one of the group.
    pub fn group_between(&self, g: &Group, lo: f64, hi: f64) -> BTreeSet<Id> {
        let Some(bands) = self.heights.get(g) else { return BTreeSet::new() };
        let mut out = BTreeSet::new();
        let [b0, b1] = bands_of(lo, hi, 1);
        if b0 == ANY {
            bands.values().for_each(|set| out.extend(set.iter().copied()));
            return out;
        }
        for set in std::iter::once(bands.get(&ANY)).chain(bands.range(b0 - 1..=b1 + 1).map(|(_, s)| Some(s))).flatten() {
            out.extend(set.iter().copied());
        }
        out
    }

    /// The columns and structural columns whose heights may reach from `lo` to `hi` (mm, either way up), by id: every one
    /// that does, and others near.
    pub fn columns_between(&self, lo: f64, hi: f64) -> BTreeSet<Id> {
        let mut out = BTreeSet::new();
        for (group, _) in self.groups() {
            if let Group::Column { .. } = group {
                out.extend(self.group_between(group, lo, hi));
            }
        }
        out
    }

    /// The walls whose heights may reach from `lo` to `hi` (mm), wherever they are, by id: every one that does, and
    /// others near.
    pub fn walls_between(&self, lo: f64, hi: f64) -> BTreeSet<Id> {
        let mut out: BTreeSet<Id> = self.everywhere.iter().copied().collect();
        let [b0, b1] = bands_of(lo, hi, 1);
        if b0 == ANY {
            out.extend(self.walls.iter().copied());
            return out;
        }
        for set in std::iter::once(self.bands.get(&ANY)).chain(self.bands.range(b0 - 1..=b1 + 1).map(|(_, s)| Some(s))).flatten() {
            out.extend(set.iter().copied());
        }
        out
    }

    /// The elements a plan looks for among all of them ([`Lookup::other`]), by id.
    pub fn other(&self) -> impl Iterator<Item = Id> + '_ {
        self.other.iter().copied()
    }

    /// The components on `level` that may stand within `reach` mm of `p` in plan, by id: every one that does, and others
    /// in the same plan tiles. Not finite, or too far to look tile by tile, every component of the level.
    pub fn components_near(&self, level: Guid, p: crate::geom::P2, reach: f64) -> BTreeSet<Id> {
        let mut out = BTreeSet::new();
        let b = [p.0 - reach, p.1 - reach, p.0 + reach, p.1 + reach];
        match tiles_of(b) {
            Some([x0, y0, x1, y1]) if (x1 - x0 + 1).saturating_mul(y1 - y0 + 1) <= MAX_TILES => {
                for x in x0..=x1 {
                    for (_, set) in self.placed.range((level, x, y0)..=(level, x, y1)) {
                        out.extend(set.iter().copied());
                    }
                }
                if let Some(set) = self.placed.get(&(level, ANY, ANY)) {
                    out.extend(set.iter().copied());
                }
            }
            _ => {
                for (_, set) in self.placed.range((level, i64::MIN, i64::MIN)..=(level, i64::MAX, i64::MAX)) {
                    out.extend(set.iter().copied());
                }
            }
        }
        out
    }

    /// Every component, by its level and where it stands.
    pub fn components(&self) -> impl Iterator<Item = Id> + '_ {
        self.placed.values().flat_map(|set| set.iter().copied())
    }

    /// The levels, by id.
    pub fn levels(&self) -> impl Iterator<Item = Id> + '_ {
        self.levels.iter().copied()
    }

    /// The grids, by id.
    pub fn grids(&self) -> impl Iterator<Item = Id> + '_ {
        self.grids.iter().copied()
    }

    /// Whether it shares chunks with `other`: whether one was brought up to date from the other.
    #[cfg(test)]
    fn shares(&self, other: &Lookup) -> bool {
        self.refs.iter().any(|(k, c)| other.refs.get(k).is_some_and(|d| Arc::ptr_eq(c, d)))
    }
}

/// What a model derives, once asked for: its lookup, its levels' room plans and its schedules' tables. A command's copy
/// starts with none of the plans or tables — it makes them again — and with the lookup of the model it was copied from,
/// which it can bring up to date. The plans and tables are keyed by the elements' state and read the project's settings and
/// types too: a `&mut Model` change to any of those, outside a command, must reset `Derived` or replace the model.
#[derive(Default)]
pub struct Derived {
    /// The lookup, with the elements' token and version it is of.
    now: Mutex<Option<(u64, u64, Arc<Lookup>)>>,
    /// The lookup of the model this was copied from, with the token and version of the elements it is of.
    parent: Option<(u64, u64, Arc<Lookup>)>,
    /// What a slab asks of each shaft, with the token and version of the elements it is of.
    shafts: Mutex<Option<KeptShafts>>,
    /// The surfaces stormwater is followed over ([`crate::site::flow::Net`]), by what they are made of.
    flows: Mutex<Option<KeptFlows>>,
    /// The walls' and runs' tile index ([`crate::walls::Index`]), with the elements, types and project phases
    /// that determine its geometry. A phase change alone can remove a demolished finish from the final wall.
    index: Mutex<Option<KeptIndex>>,
    /// The index of the model this was copied from, taken to bring up to date when this one's is first asked for.
    parent_index: Mutex<Option<KeptIndex>>,
    /// The ports of its carriers ([`crate::routing::ports::Ports`]), with the token and version of the elements and the
    /// types and codes they were found with: what routing asks after every edit.
    ports: Mutex<Option<KeptPorts>>,
    /// The irrigation's zones and what its pipes carry ([`crate::irrigation::zones::Water`]), with what they were found with: every
    /// row of a pipes' schedule asks for them.
    water: Mutex<Option<KeptWater>>,
    /// The ports of the model this was copied from, taken to bring up to date when this one's are first asked for.
    parent_ports: Mutex<Option<KeptPorts>>,
    /// The box round every solid ([`crate::model::Model::model_box`]), with what it was made of: making every solid again for it
    /// cost a tower's 3D view seconds a frame.
    model_box: Mutex<Option<KeptBox>>,
    /// Each level's rooms' plan, with the token and version of the elements it is of.
    plans: Mutex<Option<KeptPlans>>,
    /// The outlines of what each level's cut walls enclose ([`crate::areas`]), with what they were made of: a move of a wall that
    /// area lines are on asks them several times over.
    outlines: Mutex<Option<KeptOutlines>>,
    /// Each schedule's table, with the token and version of the elements it is of.
    tables: Mutex<Option<KeptTables>>,
    /// The box each drawn view on a sheet is framed by: a command's copy of the model starts with none, and is given those the
    /// command can't have moved ([`crate::sheet::kept::carry`]).
    view_boxes: Mutex<Option<KeptViewBoxes>>,
    /// Visible model geometry before annotation, shared by revision tables, tags and title blocks.
    revision_hosts: Mutex<Option<KeptHosts>>,
    /// Each dimension's direction and where its references stand along it ([`crate::model::Model::stations`]), with what they
    /// were found from: a snap asks every dimension of the view at each move of the pointer.
    anchors: Mutex<Option<KeptAnchors>>,
    /// What each wall holds, whole and net of its openings ([`crate::view3d::wall_volume`]), with what it was measured of: a
    /// takeoff on screen asks every wall at each draw, and measuring a solid that leans or is cut costs milliseconds.
    wall_volumes: Mutex<Option<KeptVolumes>>,
    /// Each level's tags ([`crate::render::tags_of_level`]), with the token and version of the elements they are
    /// of: a plan and a snap ask them at each draw and each move of the pointer.
    level_tags: Mutex<Option<KeptLevelTags>>,
    /// The elements each plan shows ([`crate::render::shown_in_plan`]), a floor plan or (true) a ceiling plan, with the token and
    /// version of the elements they are of: every schedule on a sheet asks its plans' once.
    plan_lists: Mutex<Option<KeptPlanLists>>,
    window_units: Mutex<Option<KeptUnits>>,
    /// What tags say and where they stand by their types, kept until the elements, the types or the families change.
    /// It leans, as `tables` does, on every command working on a copy of the model, which starts with none (`clone`): a command
    /// that reads a tag and then changes a setting this isn't kept by (the units, the language) must call [`Derived::forget`].
    tag_spots: Mutex<Option<KeptSpots>>,
    /// The rows a keynote legend has before its filters and the tags that say them ([`crate::classification::keynotes::notes`]),
    /// with the token and version of the elements they are of: one legend on ten sheets makes them once. It leans on a command's
    /// copy starting with none, as `tag_spots` does.
    notes: Mutex<Option<(u64, u64, Arc<crate::classification::keynotes::Notes>)>>,
    /// Each view's snap candidates outside the tiles by their boxes ([`crate::snap::Far`]), with what they are of: a snap asked
    /// a tower's storey's ten thousand of them at every move of the pointer. Shared by the model's copies, which find theirs
    /// there (a copy of the same elements) or bring up to date their parent's (one an edit made).
    snap_far: Arc<Mutex<Vec<KeptFar>>>,
    /// Views' looks ([`crate::graphics::Look::with`]), each with the token and version of the elements and what else it is of:
    /// a plan, a snap and the 3D view ask at each draw, and with a link's elements each look was every one of them.
    looks: Mutex<Vec<KeptLook>>,
    /// Those of the model this was copied from, brought up to date by what changed when one is first asked for.
    parent_looks: Vec<KeptLook>,
    /// Each component shape's pieces in its own axes, with the families they were made of: shared by the model's copies, so a
    /// plan drawn again (a pan, an edit) makes no family's geometry again.
    pub(crate) shapes: crate::component_geometry::shape::Shapes,
    /// The shapes made for something other than a component's drawing ([`Derived::shape`]): a railing's uprights, a tag's reach.
    made_shapes: Arc<Mutex<KeptLines<crate::component_geometry::DefaultShape>>>,
    /// Model lines share their own cache across snapshots.
    model_lines: Arc<Mutex<KeptLines<Vec<crate::family::ModelLinePart>>>>,
    /// Each shape's symbols on upright planes, shared as the model lines are.
    facing_lines: Arc<Mutex<KeptLines<crate::family::elevation::FacingLines>>>,
    /// The planes and flat faces dimensions measure to on each shape ([`crate::family_parts`]), shared so too.
    family_parts: Arc<Mutex<KeptLines<crate::family_parts::Parts>>>,
    /// What plans cut of columns' shapes in their own axes ([`Derived::column_cut`]), shared so too.
    column_cuts: Arc<Mutex<KeptLines<crate::render::ColumnCut, ColumnCutKey>>>,
    pub(crate) component_index: crate::component_geometry::index::Store,
    /// The schedules' rows, brought up to date by what an edit reaches ([`crate::schedule::rows`]): the copies share them.
    schedule_rows: Arc<Mutex<crate::schedule::rows::Store>>,
    /// Each framed wall's members ([`crate::framing::wall`]), with the token and version of the elements and the types they were
    /// worked out from: a plan redrawn as it pans asks every framed wall on its level again.
    framing: Mutex<Option<KeptFraming>>,
    /// Toposolids' whole tops ([`crate::site::topo::whole_top`]) by what they are made of: shared by the model's copies, so a
    /// survey of thousands of points is triangulated once, not at each draw.
    tops: Arc<Mutex<crate::site::pieces::Recent<crate::site::pieces::Top>>>,
    /// The ground under each toposolid a pipe follows, with the toposolids and the levels it was made of as they were: shared
    /// by the model's copies, whose elements keep their revisions.
    grounds: Arc<Mutex<HashMap<Id, KeptGround>>>,
    /// Shaped tops' triangulations in plan ([`Model::triangulated`]) by what they are made of there: an outline, its
    /// holes, its points' places and its split lines, never a height. Shared by the model's copies, so the check after a
    /// command and the drawing after it triangulate once between them, and a point moved up or down not at all.
    top_plans: Arc<Mutex<crate::site::pieces::Recent<KeptPlan>>>,
    /// Shaped tops' planes ([`Model::shape_planes`]) by what they are made of, heights too: a command and the drawing after
    /// it ask for them again and again.
    planes: Arc<Mutex<crate::site::pieces::Recent<KeptPlanes>>>,
    /// The last triangulation of each large top, by its outline and holes, for a change of its points or lines to start
    /// from ([`crate::triangulation::Net::edited`]): the one used last is last.
    nets: Arc<Mutex<Vec<KeptNet>>>,
    /// What is kept of toposurfaces ([`crate::site::toposurface::Kept`]) by what they are made of: shared by the model's
    /// copies, so a survey's pieces and edges are made once.
    surfaces: Arc<Mutex<HashMap<u64, Arc<crate::site::toposurface::Kept>>>>,
    /// Each roof's plan pieces and the plane over each, from below or above ([`crate::walls`]' bounds of a wall attached to it),
    /// with the token and version of the elements and the types they were worked out from: a wall's height is asked again and
    /// again as its joins and solid are made, and working the roof out each time made a house of 98 attached walls' 3D view
    /// take half a minute.
    roof_bounds: Mutex<Option<KeptRoofBounds>>,
    /// Each roof's lines a fascia could hang from ([`crate::fascia::edge_lines`]), with the token and version of the elements and
    /// the types they were worked out from: the Fascia tool asks every roof's at each move of the pointer.
    fascia_lines: Mutex<Option<KeptFasciaLines>>,
    /// The slopes from below of each roof a truss is under, with the token and version of the elements and the types.
    roof_unders: Mutex<Option<KeptRoofUnders>>,
    /// Each truss worked out ([`crate::truss::worked`]), with what it was worked out from: shared by the model's copies.
    trusses: Arc<Mutex<HashMap<crate::model::Id, crate::truss::Kept>>>,
    /// Each attached wall's lowest base and highest top ([`crate::walls::heights`]), by what they're worked out from, with the
    /// token and version of the elements and the types: asked of every wall a join or a solid meets.
    wall_heights: Mutex<Option<KeptHeights>>,
    /// Profile families' outlines ([`crate::family::Family::profile_regions`]) by family and type, of one state of the families:
    /// shared by the model's copies, as the shapes are, so a sweep's every piece, end and extent, and every redraw, reads its
    /// profile once.
    profiles: Arc<Mutex<KeptProfiles>>,
    /// Sloped ceilings worked out ([`crate::ceilings::Shape`]), or why they can't be, by what they are made of: shared by the
    /// model's copies, so the check after a command, the plans and the 3D view find where the slopes meet once between them.
    ceilings: Arc<Mutex<HashMap<Vec<u64>, KeptCeiling>>>,
    /// Stairs' meshes ([`crate::stairs::treads::shaped`]) by what they are made of, and how many bytes they are: shared by the
    /// model's copies, so a section drawn again, a snap over a stair and another stair's edit make none again.
    treads: Arc<Mutex<KeptTreads>>,
    /// Walls with their reveals cut out ([`Derived::grooved`]), by what went into the cut: shared by the model's copies, so a
    /// view drawn again, or an edit elsewhere, cuts no groove again.
    grooved: Arc<Mutex<KeptGrooved>>,
    /// Where the elements that cut each other by material are and what each fills before another cuts it
    /// ([`crate::view3d::weave`]), with what they were made of.
    weave: Mutex<Option<KeptWeave>>,
    /// What a view asks of each roof ([`roofs`]), by what the roof is made of: shared by the model's copies, so a plan drawn again
    /// after an edit works out only the roofs the edit changed.
    roofs: Arc<Mutex<roofs::Kept>>,
    /// Each creeper's leaves ([`creepers`]), shared by the model's copies.
    creepers: Arc<Mutex<creepers::Kept>>,
}

/// A sloped ceiling worked out, or why it can't be.
type KeptCeiling = Result<Arc<crate::ceilings::Shape>, String>;

/// The most sloped ceilings kept; past that they are let go, all at once.
const CEILINGS_KEPT: usize = 4096;

/// What [`crate::view3d::weave`] keeps of a model: the token and version of the elements and the library it is of, the
/// elements' boxes, and each element's skins by the view they are of, with how many triangles those are.
struct KeptWeave {
    of: (u64, u64),
    types: crate::shared::Identity<crate::model::Types>,
    families: crate::shared::Identity<BTreeMap<String, crate::family::Family>>,
    materials: crate::shared::Identity<BTreeMap<String, crate::model::Material>>,
    near: Option<Arc<crate::view3d::weave::Near>>,
    skins: HashMap<(Id, u64), Arc<Vec<crate::view3d::weave::Skin>>>,
    triangles: usize,
    /// What each element's layers gain and lose by it, once asked for.
    changes: HashMap<Id, Arc<crate::view3d::weave::Changes>>,
}

/// A top's triangulation, by its outline and holes.
type KeptNet = (u64, Arc<crate::triangulation::Net>);

/// Wall solids with reveals cut out of them, or none where the cut fails.
type Grooved = Arc<Option<Vec<crate::view3d::Solid>>>;

/// What a wall's reveals were last cut from and what was left: compared whole, so nothing else need say it is out of date.
struct GroovedWall {
    straight: bool,
    body: Vec<crate::view3d::Solid>,
    grooves: Vec<Vec<[crate::view3d::P3; 3]>>,
    left: Grooved,
    triangles: usize,
}

/// The walls kept grooved, one cut each, within [`GROOVED_TRIANGLES`].
#[derive(Default)]
struct KeptGrooved {
    walls: HashMap<Id, GroovedWall>,
    triangles: usize,
}

/// The most triangles kept of grooved walls and their grooves with a model's copies (about 70 MB, a house's being a few); past that
/// they are let go, all at once.
const GROOVED_TRIANGLES: usize = 1_000_000;

/// Stairs' meshes kept ([`Derived::treads`]) by what they are made of, and how many bytes they are.
#[derive(Default)]
struct KeptTreads {
    solids: HashMap<u64, Arc<Vec<crate::stairs::Solid>>>,
    bytes: usize,
}

/// The most bytes of stairs' meshes kept with a model's copies; past that they are let go, all at once.
const TREADS_BYTES: usize = 128 << 20;

/// A shaped top's triangulation in plan, or why it has none, shared by whoever asks.
pub(crate) type KeptPlan = Arc<Result<crate::triangulation::Triangulation, String>>;

/// A shaped top's planes, or why it has none, shared by whoever asks.
pub(crate) type KeptPlanes = Arc<Result<Vec<crate::model::Slope>, String>>;

/// The most triangulations kept to change, and the fewest corners one is kept for: a smaller one is made anew as quickly.
const NETS_KEPT: usize = 8;
const NET_CORNERS: usize = 200;

/// The most toposolid tops kept, and the most pieces in them together; past that the oldest are let go.
const TOPS_KEPT: usize = 512;
const PIECES_KEPT: usize = 6_000_000;

/// The most grounds kept ([`Derived::ground`]); past that they are let go, all at once.
const GROUNDS_KEPT: usize = 64;

/// A profile family type's outline as [`crate::family::Family::profile_regions`] answers it.
pub(crate) type Outline = Result<Arc<Vec<crate::geom::Region>>, String>;

/// A profile family's name, its type's, and the parameter a host sets with its value's bits.
type OutlineKey = (String, String, Option<(String, u64)>);

/// Profile outlines kept ([`Derived::profile`]), of one state of the families, at most [`PROFILES`] of them.
#[derive(Default)]
struct KeptProfiles {
    families: Option<crate::shared::Identity<BTreeMap<String, crate::family::Family>>>,
    /// By family, type, and the parameter a host sets with its value's bits.
    outlines: HashMap<OutlineKey, Outline>,
}

/// The most profile outlines kept with a model's copies; past that they are let go, all at once.
const PROFILES: usize = 4096;

/// Resolved lines of component shapes, for one state of the families.
struct KeptLines<T, K = crate::component_geometry::Key> {
    families: Option<crate::shared::Identity<BTreeMap<String, crate::family::Family>>>,
    lines: HashMap<K, Arc<T>>,
    bytes: usize,
}

impl<T, K> Default for KeptLines<T, K> {
    fn default() -> Self {
        Self { families: None, lines: HashMap::new(), bytes: 0 }
    }
}

/// The lines of shape `key`, of families `families`, as `store` keeps them; else made by `make`, and kept while all that is
/// kept, each `bytes` big, stays within [`MODEL_LINES_BYTES`].
fn kept_lines<T, K: Clone + Eq + std::hash::Hash>(
    store: &Mutex<KeptLines<T, K>>,
    families: &crate::shared::Shared<BTreeMap<String, crate::family::Family>>,
    key: &K,
    make: impl FnOnce() -> T,
    bytes: impl Fn(&T) -> usize,
) -> Arc<T> {
    if let Ok(kept) = store.lock()
        && kept.families.as_ref().is_some_and(|f| f.is_of(families))
        && let Some(lines) = kept.lines.get(key)
    {
        return Arc::clone(lines);
    }
    let made = Arc::new(make());
    if let Ok(mut kept) = store.lock() {
        if !kept.families.as_ref().is_some_and(|f| f.is_of(families)) {
            *kept = KeptLines { families: Some(families.identity()), ..KeptLines::default() };
        }
        if let Some(lines) = kept.lines.get(key) {
            return Arc::clone(lines);
        }
        let bytes = bytes(&made) + size_of::<K>();
        if bytes > MODEL_LINES_BYTES {
            return made;
        }
        if kept.bytes + bytes > MODEL_LINES_BYTES {
            kept.lines.clear();
            kept.bytes = 0;
        }
        kept.bytes += bytes;
        kept.lines.insert(key.clone(), Arc::clone(&made));
    }
    made
}

/// What a shape's key holds beside itself, for the stores that keep things by it.
fn key_text(key: &crate::component_geometry::Key) -> usize {
    key.0.capacity() + key.1.capacity() + key.3.capacity()
}

/// The most bytes of one kind of shapes' lines kept with a model's copies.
const MODEL_LINES_BYTES: usize = 512 << 20;

/// A column's shape, how finely its curves are built, and how high over its base it is cut (as bits).
pub(crate) type ColumnCutKey = (crate::component_geometry::Key, crate::family::Fineness, u64);

/// A look kept: the elements' token and version, what else it is of, whether it looked at each element, and the look.
type KeptLook = (u64, u64, Arc<crate::graphics::LookOf>, bool, crate::graphics::Look);

/// The most looks kept with a model: a window's views, and the 3D view's.
const LOOKS: usize = 16;

#[cfg(test)]
thread_local! {
    /// How many looks were made of every element rather than kept or brought up to date: what tests count.
    pub(crate) static LOOKS_MADE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// How many cuts of columns were worked out rather than kept.
    pub(crate) static COLUMN_CUTS_MADE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A model's box, with the token and version of its elements and the types, families and materials it was made of.
type KeptBox = (
    u64,
    u64,
    crate::shared::Identity<crate::model::Types>,
    crate::shared::Identity<BTreeMap<String, crate::family::Family>>,
    crate::shared::Identity<BTreeMap<String, crate::model::Material>>,
    Option<([f64; 3], [f64; 3])>,
);

type KeptGround = (Vec<(Id, crate::ids::Revision)>, Arc<crate::site::ground::Ground>);
type KeptShafts = (u64, u64, Arc<Vec<ShaftReach>>);
type KeptFlows = (u64, u64, HashMap<u64, Arc<crate::site::flow::Net>>);
type KeptIndex = (u64, u64, crate::shared::Identity<crate::model::Types>, Arc<[String]>, Arc<crate::walls::Index>);
type KeptWater = (
    u64,
    u64,
    crate::shared::Identity<crate::model::Types>,
    crate::shared::Identity<crate::codes::Codes>,
    crate::shared::Identity<Families>,
    Arc<crate::irrigation::zones::Water>,
);
type KeptPorts = (
    u64,
    u64,
    crate::shared::Identity<crate::model::Types>,
    crate::shared::Identity<crate::codes::Codes>,
    crate::shared::Identity<Families>,
    Arc<crate::routing::ports::Ports>,
);
type Families = BTreeMap<String, crate::family::Family>;
type KeptPlans = (u64, u64, HashMap<(Guid, crate::model::RoomArea, crate::model::WallArea, Option<String>), Arc<crate::rooms::Plan>>);
type KeptOutlines = (u64, u64, crate::shared::Identity<crate::model::Types>, HashMap<(Guid, u64), Outlines>);
/// A level's outlines, each in stretches along its walls.
pub(crate) type Outlines = Arc<Vec<Vec<crate::areas::Run>>>;
/// What each drawn view shows, as a box ([`crate::sheet::kept`]), of the elements in this state and of these types and families.
type KeptViewBoxes = (
    (u64, u64),
    crate::shared::Identity<crate::model::Types>,
    crate::shared::Identity<BTreeMap<String, crate::family::Family>>,
    BTreeMap<Guid, crate::sheet::kept::Kept>,
);
type KeptHosts =
    ((u64, u64), crate::shared::Identity<crate::model::Types>, crate::shared::Identity<Families>, HashMap<(Guid, u64), FramedOwners>);

struct FramedOwners {
    /// Eligible clouds and whether they contribute to the frame. The system and show mode can change without an element edit.
    clouds: Vec<(Id, bool)>,
    owners: Arc<BTreeSet<Id>>,
}
type KeptTables = (u64, u64, HashMap<crate::schedule::TableKey, Arc<crate::schedule::Table>>);
/// A dimension's direction and its references' places along it, from its line's point.
pub(crate) type Anchors = Arc<(crate::geom::P2, Vec<f64>)>;
type KeptAnchors = (
    u64,
    u64,
    crate::shared::Identity<crate::model::Types>,
    crate::shared::Identity<BTreeMap<String, crate::family::Family>>,
    HashMap<Id, Anchors>,
);
/// What tells one tag's words and usual place from another's within one state of the elements: what it names, its plan where it has one
/// of its own, how it lies and its type. It must name everything `Model::typed_tag` reads of the tag.
type SpotKey = (Guid, Option<Guid>, u8, String, Option<(Option<Guid>, Option<[u64; 2]>)>, Option<String>, Option<[String; 4]>);
/// A typed tag's words, its usual place and, for a material's, its leader's end.
pub(crate) type TagSpot = (crate::tag_types::Words, crate::geom::P2, Option<crate::tag_parts::End>);
/// The words and usual places of tags, each with the tag type and text types it was found with: a command may change those midway.
type KeptSpots = (
    u64,
    u64,
    crate::shared::Identity<crate::model::Types>,
    crate::shared::Identity<BTreeMap<String, crate::family::Family>>,
    HashMap<SpotKey, (crate::tag_types::TagType, Vec<Option<crate::text::TextType>>, Arc<TagSpot>)>,
);
/// Each wall's windows' units, and what the project calls the value that joins them.
type KeptUnits = (
    u64,
    u64,
    crate::shared::Identity<crate::model::Types>,
    crate::shared::Identity<BTreeMap<String, crate::family::Family>>,
    HashMap<Guid, Arc<Vec<crate::window_units::Unit>>>,
);
type KeptVolumes = (
    u64,
    u64,
    crate::shared::Identity<crate::model::Types>,
    crate::shared::Identity<BTreeMap<String, crate::family::Family>>,
    HashMap<(Id, bool), f64>,
);
type KeptLevelTags = (u64, u64, HashMap<Guid, Arc<BTreeSet<Id>>>);
type KeptPlanLists = (u64, u64, HashMap<(Guid, bool), Arc<BTreeSet<Id>>>);

/// The views' [`crate::snap::Far`], by view and whether a stair lends only its line's corners, with the token and version of
/// the elements and the types and families they were made with.
/// The most states of the elements [`Derived`]'s snap candidates are kept for, among a model's copies.
const FARS: usize = 4;

type KeptFar = (
    u64,
    u64,
    crate::shared::Identity<crate::model::Types>,
    crate::shared::Identity<BTreeMap<String, crate::family::Family>>,
    Lettering,
    HashMap<(Id, bool), Arc<crate::snap::Far>>,
);
/// What a typed tag stands by beside its element: the tag types and the text types.
type Lettering = (BTreeMap<String, crate::tag_types::TagType>, BTreeMap<String, crate::text::TextType>);
/// A wall's framing as [`crate::framing::wall`] answers it.
type Framed = Result<Option<Arc<crate::framing::Framing>>, String>;
type KeptFraming = (u64, u64, crate::shared::Identity<crate::model::Types>, HashMap<crate::model::Id, Framed>);

/// A roof's plan pieces, each with the plane over it, from below or above (`walls::Bound`).
pub(crate) type RoofBound = Arc<Vec<(Vec<crate::geom::P2>, crate::walls::Plane)>>;
/// What an attached wall's heights are worked out from, besides what it's attached to: its type and location line, its axis,
/// its levels and offsets and height (as bits), and what its base and top are attached to. It must name everything
/// `walls::measured_heights` reads of the wall: within one state of the elements it is all that tells two walls apart, one a
/// tool hasn't placed yet among them.
type HeightKey = (String, crate::model::Location, [u64; 8], [Option<crate::ids::Guid>; 4]);
type KeptHeights = (u64, u64, crate::shared::Identity<crate::model::Types>, HashMap<HeightKey, (f64, f64)>);
type FasciaLines = Arc<Vec<crate::fascia::EdgeLine>>;
type RoofUnder = Arc<Result<Vec<crate::model::Slope>, String>>;
type KeptRoofUnders = (u64, u64, crate::shared::Identity<crate::model::Types>, HashMap<crate::model::Id, RoofUnder>);
type KeptFasciaLines = (u64, u64, crate::shared::Identity<crate::model::Types>, HashMap<crate::model::Id, FasciaLines>);
type KeptRoofBounds = (u64, u64, crate::shared::Identity<crate::model::Types>, HashMap<(crate::model::Id, bool), RoofBound>);

/// A shaft as a slab asks of it: its span, its plan box [x0, y0, x1, y1] and its outline.
#[derive(Debug)]
pub struct ShaftReach {
    pub id: Id,
    pub bottom: f64,
    pub top: f64,
    pub plan: [f64; 4],
    pub boundary: Vec<crate::geom::P2>,
}

impl Derived {
    fn current(&self) -> Option<(u64, u64, Arc<Lookup>)> {
        self.now.lock().ok().and_then(|now| now.clone())
    }

    /// What `make` finds of the shafts of `elements`, kept until they change.
    pub fn shafts(&self, elements: &Elements, make: impl FnOnce() -> Vec<ShaftReach>) -> Arc<Vec<ShaftReach>> {
        let (token, version) = elements.state();
        if let Ok(now) = self.shafts.lock()
            && let Some((t, v, table)) = now.as_ref()
            && (*t, *v) == (token, version)
        {
            return Arc::clone(table);
        }
        let made = Arc::new(make());
        if let Ok(mut now) = self.shafts.lock() {
            *now = Some((token, version, Arc::clone(&made)));
        }
        made
    }

    /// The surface stormwater is followed over for `stamp` (what it is made of), kept until the elements change.
    pub(crate) fn flow(
        &self,
        elements: &Elements,
        stamp: u64,
        make: impl FnOnce() -> Result<Arc<crate::site::flow::Net>, String>,
    ) -> Result<Arc<crate::site::flow::Net>, String> {
        let state = elements.state();
        if let Ok(now) = self.flows.lock()
            && let Some((t, v, kept)) = now.as_ref()
            && (*t, *v) == state
            && let Some(net) = kept.get(&stamp)
        {
            return Ok(Arc::clone(net));
        }
        let made = make()?;
        if let Ok(mut now) = self.flows.lock() {
            match now.as_mut() {
                Some((t, v, kept)) if (*t, *v) == state && kept.len() < 8 => {
                    kept.insert(stamp, Arc::clone(&made));
                }
                _ => *now = Some((state.0, state.1, HashMap::from([(stamp, Arc::clone(&made))]))),
            }
        }
        Ok(made)
    }

    /// Reuse a wall index only while the project phases and types still match. Appending a phase
    /// can change the effective wall layers without touching the wall or its type.
    pub(crate) fn index(
        &self,
        elements: &Elements,
        types: &crate::shared::Shared<crate::model::Types>,
        phases: &[String],
        make: impl FnOnce() -> crate::walls::Index,
        update: impl FnOnce(&crate::walls::Index, &BTreeSet<Id>) -> crate::walls::Index,
    ) -> Arc<crate::walls::Index> {
        let (token, version) = elements.state();
        // Made under the lock: threads drawing a plan side by side ask at once, and each made one of every element.
        let Ok(mut now) = self.index.lock() else { return Arc::new(make()) };
        if let Some((t, v, of, order, index)) = now.as_ref()
            && (*t, *v) == (token, version)
            && of.is_of(types)
            && order.as_ref() == phases
        {
            return Arc::clone(index);
        }
        let parent = self.parent_index.lock().ok().and_then(|mut p| p.take());
        let made = match (parent, elements.touched()) {
            (Some((t, v, of, order, parent)), Some(ids)) if (t, v) == elements.base() && of.is_of(types) && order.as_ref() == phases => {
                Arc::new(update(&parent, &ids))
            }
            _ => Arc::new(make()),
        };
        *now = Some((token, version, types.identity(), Arc::from(phases), Arc::clone(&made)));
        made
    }

    /// The irrigation of `elements` with `types`, `codes` and `families`, kept until any of them changes, or made by `make`.
    pub(crate) fn irrigation(
        &self,
        elements: &Elements,
        (types, codes, families): (
            &crate::shared::Shared<crate::model::Types>,
            &crate::shared::Shared<crate::codes::Codes>,
            &crate::shared::Shared<Families>,
        ),
        make: impl FnOnce() -> Result<crate::irrigation::zones::Water, String>,
    ) -> Result<Arc<crate::irrigation::zones::Water>, String> {
        let (token, version) = elements.state();
        if let Ok(now) = self.water.lock()
            && let Some((t, v, ty, co, fa, water)) = now.as_ref()
            && (*t, *v) == (token, version)
            && ty.is_of(types)
            && co.is_of(codes)
            && fa.is_of(families)
        {
            return Ok(Arc::clone(water));
        }
        let made = Arc::new(make()?);
        if let Ok(mut now) = self.water.lock() {
            *now = Some((token, version, types.identity(), codes.identity(), families.identity(), Arc::clone(&made)));
        }
        Ok(made)
    }

    /// The ports of the carriers of `elements` with `types`, `codes` and `families` (whose connectors a fitting's ports
    /// are), kept until any of them changes: the ports of the model this was copied from brought up to date by `update`
    /// with what changed, when they were found with the same types, codes and families; else made by `make`.
    pub(crate) fn ports(
        &self,
        elements: &Elements,
        (types, codes, families): (
            &crate::shared::Shared<crate::model::Types>,
            &crate::shared::Shared<crate::codes::Codes>,
            &crate::shared::Shared<Families>,
        ),
        make: impl FnOnce() -> crate::routing::ports::Ports,
        update: impl FnOnce(&crate::routing::ports::Ports, &BTreeSet<Id>) -> crate::routing::ports::Ports,
    ) -> Arc<crate::routing::ports::Ports> {
        let (token, version) = elements.state();
        let Ok(mut now) = self.ports.lock() else { return Arc::new(make()) };
        if let Some((t, v, ty, co, fa, ports)) = now.as_ref()
            && (*t, *v) == (token, version)
            && ty.is_of(types)
            && co.is_of(codes)
            && fa.is_of(families)
        {
            return Arc::clone(ports);
        }
        let parent = self.parent_ports.lock().ok().and_then(|mut p| p.take());
        let made = match (parent, elements.touched()) {
            (Some((t, v, ty, co, fa, parent)), Some(ids))
                if (t, v) == elements.base() && ty.is_of(types) && co.is_of(codes) && fa.is_of(families) =>
            {
                Arc::new(update(&parent, &ids))
            }
            _ => Arc::new(make()),
        };
        *now = Some((token, version, types.identity(), codes.identity(), families.identity(), Arc::clone(&made)));
        made
    }

    /// What `make` finds of the plan of `key`'s level, kept until the elements change.
    pub(crate) fn room_plan(
        &self,
        elements: &Elements,
        key: (Guid, crate::model::RoomArea, crate::model::WallArea, Option<String>),
        make: impl FnOnce() -> crate::rooms::Plan,
    ) -> Arc<crate::rooms::Plan> {
        let (token, version) = elements.state();
        if let Ok(now) = self.plans.lock()
            && let Some((t, v, plans)) = now.as_ref()
            && (*t, *v) == (token, version)
            && let Some(plan) = plans.get(&key)
        {
            return Arc::clone(plan);
        }
        let made = Arc::new(make());
        if let Ok(mut now) = self.plans.lock() {
            if now.as_ref().is_none_or(|(t, v, _)| (*t, *v) != (token, version)) {
                *now = Some((token, version, HashMap::new()));
            }
            if let Some((_, _, plans)) = now.as_mut() {
                plans.insert(key, Arc::clone(&made));
            }
        }
        made
    }

    /// What `make` finds of the outlines of the walls `level`'s plan cuts at the height given with it (as bits), kept until the elements or the types change.
    pub(crate) fn outlines(
        &self,
        elements: &Elements,
        types: &crate::shared::Shared<crate::model::Types>,
        level: (Guid, u64),
        make: impl FnOnce() -> Vec<Vec<crate::areas::Run>>,
    ) -> Outlines {
        let state = elements.state();
        if let Ok(now) = self.outlines.lock()
            && let Some((t, v, of, kept)) = now.as_ref()
            && (*t, *v) == state
            && of.is_of(types)
            && let Some(found) = kept.get(&level)
        {
            return Arc::clone(found);
        }
        let made = Arc::new(make());
        if let Ok(mut now) = self.outlines.lock() {
            match now.as_mut() {
                Some((t, v, of, kept)) if (*t, *v) == state && of.is_of(types) => {
                    kept.insert(level, Arc::clone(&made));
                }
                _ => *now = Some((state.0, state.1, types.identity(), HashMap::from([(level, Arc::clone(&made))]))),
            }
        }
        made
    }

    /// Takes what is kept of the walls (their index, heights and outlines, and the roofs over them) from the elements' state `was` to
    /// `now`, where all that changed between the two is area lines and areas, which none of it is made of.
    pub(crate) fn walls_stand(&self, was: (u64, u64), now: (u64, u64)) {
        fn to(t: &mut u64, v: &mut u64, was: (u64, u64), now: (u64, u64)) {
            if (*t, *v) == was {
                (*t, *v) = now;
            }
        }
        if let Ok(mut kept) = self.index.lock()
            && let Some((t, v, ..)) = kept.as_mut()
        {
            to(t, v, was, now);
        }
        if let Ok(mut kept) = self.outlines.lock()
            && let Some((t, v, ..)) = kept.as_mut()
        {
            to(t, v, was, now);
        }
        if let Ok(mut kept) = self.wall_heights.lock()
            && let Some((t, v, ..)) = kept.as_mut()
        {
            to(t, v, was, now);
        }
        if let Ok(mut kept) = self.roof_bounds.lock()
            && let Some((t, v, ..)) = kept.as_mut()
        {
            to(t, v, was, now);
        }
    }

    /// The box round every solid of `m`, made by `make` and kept until what it is made of changes.
    pub(crate) fn model_box(
        &self,
        m: &crate::model::Model,
        make: impl FnOnce() -> Option<([f64; 3], [f64; 3])>,
    ) -> Option<([f64; 3], [f64; 3])> {
        let (token, version) = m.elements.state();
        if let Ok(now) = self.model_box.lock()
            && let Some((t, v, types, families, materials, b)) = now.as_ref()
            && (*t, *v) == (token, version)
            && types.is_of(&m.types)
            && families.is_of(&m.families)
            && materials.is_of(&m.materials)
        {
            return *b;
        }
        let made = make();
        if let Ok(mut now) = self.model_box.lock() {
            *now = Some((token, version, m.types.identity(), m.families.identity(), m.materials.identity(), made));
        }
        made
    }

    /// A paper view's visible owners. No lock is held while a view is being projected.
    pub(crate) fn revision_hosts(
        &self,
        m: &crate::model::Model,
        view: Guid,
        scale: f64,
        clouds: Vec<(Id, bool)>,
        make: impl FnOnce() -> BTreeSet<Id>,
    ) -> Arc<BTreeSet<Id>> {
        let key = (view, scale.to_bits());
        let valid =
            |(state, types, families, _): &KeptHosts| *state == m.elements.state() && types.is_of(&m.types) && families.is_of(&m.families);
        if let Ok(kept) = self.revision_hosts.lock()
            && let Some((_, _, _, all)) = kept.as_ref().filter(|k| valid(k))
            && let Some(entry) = all.get(&key).filter(|entry| entry.clouds == clouds)
        {
            return Arc::clone(&entry.owners);
        }
        let found = Arc::new(make());
        if let Ok(mut kept) = self.revision_hosts.lock() {
            if kept.as_ref().is_none_or(|k| !valid(k)) {
                *kept = Some((m.elements.state(), m.types.identity(), m.families.identity(), HashMap::new()));
            }
            if let Some((_, _, _, all)) = kept.as_mut() {
                all.insert(key, FramedOwners { clouds, owners: Arc::clone(&found) });
            }
        }
        found
    }

    /// The box view `view` of `m` is framed by, where it is kept.
    pub(crate) fn view_box_kept(&self, m: &crate::model::Model, view: Guid) -> Option<crate::sheet::kept::Kept> {
        let kept = self.view_boxes.lock().ok()?;
        let (state, types, families, boxes) = kept.as_ref()?;
        (*state == m.elements.state() && types.is_of(&m.types) && families.is_of(&m.families)).then(|| boxes.get(&view).copied())?
    }

    /// The box view `view` of `m` is framed by: the one kept, or what `ask` finds; nothing is kept of what isn't a drawn view.
    pub(crate) fn view_box(
        &self,
        m: &crate::model::Model,
        view: Guid,
        ask: impl FnOnce() -> Option<crate::sheet::kept::Kept>,
    ) -> Option<crate::sheet::kept::Kept> {
        if let Some(kept) = self.view_box_kept(m, view) {
            return Some(kept);
        }
        let found = ask()?;
        self.keep_view_boxes(m, BTreeMap::from([(view, found)]));
        Some(found)
    }

    /// Keeps `boxes`, what views of `m` are framed by, beside those kept of it as it is.
    pub(crate) fn keep_view_boxes(&self, m: &crate::model::Model, boxes: BTreeMap<Guid, crate::sheet::kept::Kept>) {
        let Ok(mut kept) = self.view_boxes.lock() else { return };
        match kept.as_mut() {
            Some((state, types, families, all)) if *state == m.elements.state() && types.is_of(&m.types) && families.is_of(&m.families) => {
                all.extend(boxes);
            }
            _ => *kept = Some((m.elements.state(), m.types.identity(), m.families.identity(), boxes)),
        }
    }

    /// Keeps the boxes views are framed by through a change that moves none, a viewport put elsewhere on its sheet: those of
    /// the elements in state `was` are of `elements` as they are.
    pub(crate) fn view_boxes_stand(&self, was: (u64, u64), elements: &Elements) {
        if let Ok(mut kept) = self.view_boxes.lock()
            && let Some((state, ..)) = kept.as_mut().filter(|(state, ..)| *state == was)
        {
            *state = elements.state();
        }
    }

    /// What `make` finds of the table of `key`'s schedule, kept until the elements change.
    pub(crate) fn kept_table(
        &self,
        elements: &Elements,
        key: crate::schedule::TableKey,
        make: impl FnOnce() -> Result<crate::schedule::Table, String>,
    ) -> Result<Arc<crate::schedule::Table>, String> {
        let (token, version) = elements.state();
        if let Ok(now) = self.tables.lock()
            && let Some((t, v, tables)) = now.as_ref()
            && (*t, *v) == (token, version)
            && let Some(table) = tables.get(&key)
        {
            return Ok(Arc::clone(table));
        }
        let made = Arc::new(make()?);
        if let Ok(mut now) = self.tables.lock() {
            if now.as_ref().is_none_or(|(t, v, _)| (*t, *v) != (token, version)) {
                *now = Some((token, version, HashMap::new()));
            }
            if let Some((_, _, tables)) = now.as_mut() {
                tables.insert(key, Arc::clone(&made));
            }
        }
        Ok(made)
    }

    /// The schedules' rows kept, the model's copies' too.
    pub(crate) fn schedule_rows(&self) -> Arc<Mutex<crate::schedule::rows::Store>> {
        Arc::clone(&self.schedule_rows)
    }

    /// Dimension `id`'s direction and its references' places along it in `m`, found by `make` and kept until the elements,
    /// the types or the families change (a reference's line may be a wall's face or a family's plane).
    pub(crate) fn anchors(&self, m: &crate::model::Model, id: Id, make: impl FnOnce() -> (crate::geom::P2, Vec<f64>)) -> Anchors {
        let (token, version) = m.elements.state();
        let kept = |t: &u64, v: &u64, types: &crate::shared::Identity<_>, families: &crate::shared::Identity<_>| {
            (*t, *v) == (token, version) && types.is_of(&m.types) && families.is_of(&m.families)
        };
        if let Ok(now) = self.anchors.lock()
            && let Some((t, v, types, families, all)) = now.as_ref()
            && kept(t, v, types, families)
            && let Some(a) = all.get(&id)
        {
            return Arc::clone(a);
        }
        let made = Arc::new(make());
        if let Ok(mut now) = self.anchors.lock() {
            if now.as_ref().is_none_or(|(t, v, types, families, _)| !kept(t, v, types, families)) {
                *now = Some((token, version, m.types.identity(), m.families.identity(), HashMap::new()));
            }
            if let Some((.., all)) = now.as_mut() {
                all.insert(id, Arc::clone(&made));
            }
        }
        made
    }

    /// What `make` finds a tag like `t`, of type `ty`, says and where it stands by its type: kept until the elements, the types, the
    /// families, `ty` or a text type it letters in change. The project's other settings reach it as they do a schedule's table: a
    /// command's copy of the model finds it again.
    pub(crate) fn typed_tag(
        &self,
        m: &crate::model::Model,
        t: &crate::model::Tag,
        ty: &crate::tag_types::TagType,
        make: impl FnOnce() -> TagSpot,
    ) -> Arc<TagSpot> {
        let Some(name) = &t.type_name else { return Arc::new(make()) };
        let (token, version) = m.elements.state();
        let current =
            |(a, b, types, families, _): &KeptSpots| (*a, *b) == (token, version) && types.is_of(&m.types) && families.is_of(&m.families);
        let layer = m.by_part(t, ty).then(|| (t.part, t.leader_end.map(|p| [p.0.to_bits(), p.1.to_bits()])));
        let own = t.own_words();
        let own = own.iter().any(|w| !w.is_empty()).then(|| own.map(String::clone));
        let key = (t.host, t.view, t.orientation as u8, name.clone(), layer, t.note.as_ref().map(|n| n.key.clone()), own);
        if let Ok(now) = self.tag_spots.lock()
            && let Some(kept) = now.as_ref().filter(|k| current(k))
            && let Some((of, with, spot)) = kept.4.get(&key)
            && of == ty
            && with.iter().map(Option::as_ref).eq(ty.lettering(m))
        {
            return Arc::clone(spot);
        }
        let spot = Arc::new(make());
        if let Ok(mut now) = self.tag_spots.lock() {
            if !now.as_ref().is_some_and(current) {
                *now = Some((token, version, m.types.identity(), m.families.identity(), HashMap::new()));
            }
            if let Some((.., all)) = now.as_mut() {
                all.insert(key, (ty.clone(), ty.lettering(m).map(|t| t.cloned()).collect(), Arc::clone(&spot)));
            }
        }
        spot
    }

    /// The units `make` finds among wall `wall`'s windows, kept until the elements, the types or the families change.
    pub(crate) fn window_units(
        &self,
        m: &crate::model::Model,
        wall: Guid,
        make: impl FnOnce() -> Vec<crate::window_units::Unit>,
    ) -> Arc<Vec<crate::window_units::Unit>> {
        let (token, version) = m.elements.state();
        let current =
            |(a, b, types, families, _): &KeptUnits| (*a, *b) == (token, version) && types.is_of(&m.types) && families.is_of(&m.families);
        if let Ok(now) = self.window_units.lock()
            && let Some(kept) = now.as_ref().filter(|k| current(k))
            && let Some(units) = kept.4.get(&wall)
        {
            return Arc::clone(units);
        }
        let units = Arc::new(make());
        if let Ok(mut now) = self.window_units.lock() {
            if !now.as_ref().is_some_and(current) {
                *now = Some((token, version, m.types.identity(), m.families.identity(), HashMap::new()));
            }
            if let Some((.., all)) = now.as_mut() {
                all.insert(wall, Arc::clone(&units));
            }
        }
        units
    }

    /// Wall `id`'s volume in `m`, net of its openings or whole, measured by `make` and kept until the elements, the types or the
    /// families change.
    pub(crate) fn wall_volume(&self, m: &crate::model::Model, id: Id, openings: bool, make: impl FnOnce() -> f64) -> f64 {
        let (token, version) = m.elements.state();
        let kept = |t: &u64, v: &u64, types: &crate::shared::Identity<_>, families: &crate::shared::Identity<_>| {
            (*t, *v) == (token, version) && types.is_of(&m.types) && families.is_of(&m.families)
        };
        if let Ok(now) = self.wall_volumes.lock()
            && let Some((t, v, types, families, all)) = now.as_ref()
            && kept(t, v, types, families)
            && let Some(volume) = all.get(&(id, openings))
        {
            return *volume;
        }
        let made = make();
        if let Ok(mut now) = self.wall_volumes.lock() {
            if now.as_ref().is_none_or(|(t, v, types, families, _)| !kept(t, v, types, families)) {
                *now = Some((token, version, m.types.identity(), m.families.identity(), HashMap::new()));
            }
            if let Some((.., all)) = now.as_mut() {
                all.insert((id, openings), made);
            }
        }
        made
    }

    /// What `make` finds of `level`'s tags of no view, kept until the elements change.
    pub(crate) fn level_tags(&self, elements: &Elements, level: Guid, make: impl FnOnce() -> BTreeSet<Id>) -> Arc<BTreeSet<Id>> {
        let (token, version) = elements.state();
        if let Ok(now) = self.level_tags.lock()
            && let Some((t, v, all)) = now.as_ref()
            && (*t, *v) == (token, version)
            && let Some(tags) = all.get(&level)
        {
            return Arc::clone(tags);
        }
        let made = Arc::new(make());
        if let Ok(mut now) = self.level_tags.lock() {
            if now.as_ref().is_none_or(|(t, v, _)| (*t, *v) != (token, version)) {
                *now = Some((token, version, HashMap::new()));
            }
            if let Some((_, _, all)) = now.as_mut() {
                all.insert(level, Arc::clone(&made));
            }
        }
        made
    }

    /// What `make` finds of the elements plan `key.0` shows (its ceiling plan, `key.1`), kept until the elements change.
    pub(crate) fn plan_list(&self, elements: &Elements, key: (Guid, bool), make: impl FnOnce() -> BTreeSet<Id>) -> Arc<BTreeSet<Id>> {
        let (token, version) = elements.state();
        if let Ok(now) = self.plan_lists.lock()
            && let Some((t, v, all)) = now.as_ref()
            && (*t, *v) == (token, version)
            && let Some(list) = all.get(&key)
        {
            return Arc::clone(list);
        }
        let made = Arc::new(make());
        if let Ok(mut now) = self.plan_lists.lock() {
            if now.as_ref().is_none_or(|(t, v, _)| (*t, *v) != (token, version)) {
                *now = Some((token, version, HashMap::new()));
            }
            if let Some((_, _, all)) = now.as_mut() {
                all.insert(key, Arc::clone(&made));
            }
        }
        made
    }

    /// The keynotes in use as `make` finds them, kept while the elements are the same.
    pub(crate) fn notes(
        &self,
        elements: &Elements,
        make: impl FnOnce() -> crate::classification::keynotes::Notes,
    ) -> Arc<crate::classification::keynotes::Notes> {
        let (token, version) = elements.state();
        if let Ok(now) = self.notes.lock()
            && let Some((t, v, notes)) = now.as_ref()
            && (*t, *v) == (token, version)
        {
            return Arc::clone(notes);
        }
        let made = Arc::new(make());
        if let Ok(mut now) = self.notes.lock() {
            *now = Some((token, version, Arc::clone(&made)));
        }
        made
    }

    /// What `make` finds of the snap candidates of view `key.0` outside the tiles, kept until the elements, the types, the
    /// families, or the tag types and text types a typed tag stands by change.
    pub(crate) fn snap_far(
        &self,
        m: &crate::model::Model,
        key: (Id, bool),
        make: impl FnOnce() -> crate::snap::Far,
        update: impl FnOnce(&crate::snap::Far, &BTreeSet<Id>) -> Option<crate::snap::Far>,
    ) -> Arc<crate::snap::Far> {
        let (token, version) = m.elements.state();
        let of = |k: &KeptFar, state: (u64, u64)| {
            (k.0, k.1) == state && k.2.is_of(&m.types) && k.3.is_of(&m.families) && k.4.0 == m.tag_types && k.4.1 == m.text_types
        };
        let (kept, parent) = match self.snap_far.lock() {
            Ok(all) => (
                all.iter().find(|k| of(k, (token, version))).and_then(|k| k.5.get(&key)).cloned(),
                all.iter().find(|k| of(k, m.elements.base())).and_then(|k| k.5.get(&key)).cloned(),
            ),
            Err(_) => (None, None),
        };
        if let Some(far) = kept {
            return far;
        }
        let updated = parent.zip(m.elements.touched()).and_then(|(parent, ids)| update(&parent, &ids));
        let made = Arc::new(updated.unwrap_or_else(make));
        if let Ok(mut all) = self.snap_far.lock() {
            match all.iter_mut().find(|k| of(k, (token, version))) {
                Some(k) => {
                    k.5.insert(key, Arc::clone(&made));
                }
                None => {
                    if all.len() >= FARS {
                        all.remove(0);
                    }
                    all.push((
                        token,
                        version,
                        m.types.identity(),
                        m.families.identity(),
                        (m.tag_types.clone(), m.text_types.clone()),
                        HashMap::from([(key, Arc::clone(&made))]),
                    ));
                }
            }
        }
        made
    }

    /// Wall `id`'s framing in `m`, worked out by `make` and kept until the elements or the types change.
    pub(crate) fn framing(
        &self,
        m: &crate::model::Model,
        id: crate::model::Id,
        make: impl FnOnce() -> Result<Option<crate::framing::Framing>, String>,
    ) -> Framed {
        let (token, version) = m.elements.state();
        if let Ok(now) = self.framing.lock()
            && let Some((t, v, types, kept)) = now.as_ref()
            && (*t, *v) == (token, version)
            && types.is_of(&m.types)
            && let Some(f) = kept.get(&id)
        {
            return f.clone();
        }
        let made: Framed = make().map(|f| f.map(Arc::new));
        if let Ok(mut now) = self.framing.lock() {
            if now.as_ref().is_none_or(|(t, v, types, _)| (*t, *v) != (token, version) || !types.is_of(&m.types)) {
                *now = Some((token, version, m.types.identity(), HashMap::new()));
            }
            if let Some((_, _, _, kept)) = now.as_mut() {
                kept.insert(id, made.clone());
            }
        }
        made
    }

    /// The lines a fascia could hang from on roof `id` of `m`, worked out by `make` and kept until the elements or the types
    /// change.
    pub(crate) fn fascia_lines(
        &self,
        m: &crate::model::Model,
        id: crate::model::Id,
        make: impl FnOnce() -> Vec<crate::fascia::EdgeLine>,
    ) -> FasciaLines {
        let (token, version) = m.elements.state();
        if let Ok(now) = self.fascia_lines.lock()
            && let Some((t, v, types, kept)) = now.as_ref()
            && (*t, *v) == (token, version)
            && types.is_of(&m.types)
            && let Some(lines) = kept.get(&id)
        {
            return Arc::clone(lines);
        }
        let made: FasciaLines = Arc::new(make());
        if let Ok(mut now) = self.fascia_lines.lock() {
            if now.as_ref().is_none_or(|(t, v, types, _)| (*t, *v) != (token, version) || !types.is_of(&m.types)) {
                *now = Some((token, version, m.types.identity(), HashMap::new()));
            }
            if let Some((_, _, _, kept)) = now.as_mut() {
                kept.insert(id, Arc::clone(&made));
            }
        }
        made
    }

    /// The slopes of roof `id` of `m` from below, worked out by `make` and kept until the elements or the types change.
    pub(crate) fn roof_under(
        &self,
        m: &crate::model::Model,
        id: crate::model::Id,
        make: impl FnOnce() -> Result<Vec<crate::model::Slope>, String>,
    ) -> RoofUnder {
        let (token, version) = m.elements.state();
        if let Ok(now) = self.roof_unders.lock()
            && let Some((t, v, types, kept)) = now.as_ref()
            && (*t, *v) == (token, version)
            && types.is_of(&m.types)
            && let Some(under) = kept.get(&id)
        {
            return Arc::clone(under);
        }
        let made: RoofUnder = Arc::new(make());
        if let Ok(mut now) = self.roof_unders.lock() {
            if now.as_ref().is_none_or(|(t, v, types, _)| (*t, *v) != (token, version) || !types.is_of(&m.types)) {
                *now = Some((token, version, m.types.identity(), HashMap::new()));
            }
            if let Some((_, _, _, kept)) = now.as_mut() {
                kept.insert(id, Arc::clone(&made));
            }
        }
        made
    }

    /// What is `read` of truss `id` as it is kept, if what it was made from still `holds`; else made again, given what it was.
    pub(crate) fn truss<T>(
        &self,
        id: crate::model::Id,
        holds: impl Fn(&crate::truss::Kept) -> bool,
        read: impl Fn(&crate::truss::Kept) -> T,
        make: impl FnOnce(Option<&crate::truss::Kept>) -> crate::truss::Kept,
    ) -> T {
        /// The most trusses kept: past them, those of projects closed since go with the rest.
        const MOST: usize = 50_000;
        let old = match self.trusses.lock() {
            Ok(mut kept) => {
                if let Some(k) = kept.get(&id).filter(|k| holds(k)) {
                    return read(k);
                }
                kept.remove(&id)
            }
            Err(_) => None,
        };
        let made = make(old.as_ref());
        let out = read(&made);
        if let Ok(mut kept) = self.trusses.lock() {
            if kept.len() >= MOST {
                kept.clear();
            }
            kept.insert(id, made);
        }
        out
    }

    /// Roof `id`'s plan pieces and planes, from above with `top` else from below, worked out by `make` and kept until the
    /// elements or the types change.
    pub(crate) fn roof_bound(
        &self,
        m: &crate::model::Model,
        id: crate::model::Id,
        top: bool,
        make: impl FnOnce() -> Vec<(Vec<crate::geom::P2>, crate::walls::Plane)>,
    ) -> RoofBound {
        let (token, version) = m.elements.state();
        if let Ok(now) = self.roof_bounds.lock()
            && let Some((t, v, types, kept)) = now.as_ref()
            && (*t, *v) == (token, version)
            && types.is_of(&m.types)
            && let Some(b) = kept.get(&(id, top))
        {
            return Arc::clone(b);
        }
        let made: RoofBound = Arc::new(make());
        if let Ok(mut now) = self.roof_bounds.lock() {
            if now.as_ref().is_none_or(|(t, v, types, _)| (*t, *v) != (token, version) || !types.is_of(&m.types)) {
                *now = Some((token, version, m.types.identity(), HashMap::new()));
            }
            if let Some((_, _, _, kept)) = now.as_mut() {
                kept.insert((id, top), Arc::clone(&made));
            }
        }
        made
    }

    /// Attached wall `w`'s lowest base and highest top, worked out by `make` and kept until the elements or the types change.
    pub(crate) fn wall_heights(&self, m: &crate::model::Model, w: &crate::model::Wall, make: impl FnOnce() -> (f64, f64)) -> (f64, f64) {
        let (token, version) = m.elements.state();
        let bits = [w.start.0, w.start.1, w.end.0, w.end.1, w.arc, w.base_offset, w.top_offset, w.height].map(f64::to_bits);
        let key: HeightKey = (w.type_name.clone(), w.location, bits, [Some(w.level), w.top_level, w.attach_base, w.attach_top]);
        if let Ok(now) = self.wall_heights.lock()
            && let Some((t, v, types, kept)) = now.as_ref()
            && (*t, *v) == (token, version)
            && types.is_of(&m.types)
            && let Some(h) = kept.get(&key)
        {
            return *h;
        }
        let made = make();
        if let Ok(mut now) = self.wall_heights.lock() {
            if now.as_ref().is_none_or(|(t, v, types, _)| (*t, *v) != (token, version) || !types.is_of(&m.types)) {
                *now = Some((token, version, m.types.identity(), HashMap::new()));
            }
            if let Some((_, _, _, kept)) = now.as_mut() {
                kept.insert(key, made);
            }
        }
        made
    }

    /// The outline of profile family `family`'s type `type_name` in `families`: kept, or worked out and kept. None when there
    /// is no family of that name.
    pub(crate) fn profile(
        &self,
        families: &crate::shared::Shared<BTreeMap<String, crate::family::Family>>,
        family: &str,
        type_name: &str,
    ) -> Option<Outline> {
        self.profile_seeded(families, family, type_name, None)
    }

    /// [`Derived::profile`], with the family's parameter `seed` names set to its value (a nosing's `Thickness`).
    pub(crate) fn profile_seeded(
        &self,
        families: &crate::shared::Shared<BTreeMap<String, crate::family::Family>>,
        family: &str,
        type_name: &str,
        seed: Option<(&str, f64)>,
    ) -> Option<Outline> {
        let f = families.get(family)?;
        let key = (family.to_string(), type_name.to_string(), seed.map(|(name, v)| (name.to_string(), v.to_bits())));
        if let Ok(kept) = self.profiles.lock()
            && kept.families.as_ref().is_some_and(|k| k.is_of(families))
            && let Some(outline) = kept.outlines.get(&key)
        {
            return Some(outline.clone());
        }
        let seeds = seed.map(|(name, v)| (name.to_string(), crate::family::Val::Number(v))).into_iter().collect();
        let made: Outline = f.profile_regions(type_name, &seeds).map(Arc::new);
        if let Ok(mut kept) = self.profiles.lock() {
            if !kept.families.as_ref().is_some_and(|k| k.is_of(families)) {
                *kept = KeptProfiles { families: Some(families.identity()), ..KeptProfiles::default() };
            }
            if kept.outlines.len() >= PROFILES {
                kept.outlines.clear();
            }
            kept.outlines.insert(key, made.clone());
        }
        Some(made)
    }

    /// Wall `id`'s solids `body` with `grooves` cut out, as `cut` answers it for a `straight` wall or a curved one: kept while
    /// all of these are the same, or cut and kept.
    pub(crate) fn grooved(
        &self,
        id: Id,
        straight: bool,
        body: &[crate::view3d::Solid],
        grooves: Vec<Vec<[crate::view3d::P3; 3]>>,
        cut: impl FnOnce(&[Vec<[crate::view3d::P3; 3]>]) -> Option<Vec<crate::view3d::Solid>>,
    ) -> Grooved {
        if let Ok(kept) = self.grooved.lock()
            && let Some(k) = kept.walls.get(&id)
            && k.straight == straight
            && k.grooves == grooves
            && k.body == body
        {
            return Arc::clone(&k.left);
        }
        let left: Grooved = Arc::new(cut(&grooves));
        let count = |solids: &[crate::view3d::Solid]| solids.iter().map(crate::view3d::Solid::kept_size).sum::<usize>();
        let triangles = count(body) + grooves.iter().map(Vec::len).sum::<usize>() + left.as_deref().map_or(0, count);
        if triangles <= GROOVED_TRIANGLES
            && let Ok(mut kept) = self.grooved.lock()
        {
            if let Some(old) = kept.walls.remove(&id) {
                kept.triangles = kept.triangles.saturating_sub(old.triangles);
            }
            if kept.triangles + triangles > GROOVED_TRIANGLES {
                *kept = KeptGrooved::default();
            }
            kept.triangles += triangles;
            kept.walls.insert(id, GroovedWall { straight, body: body.to_vec(), grooves, left: Arc::clone(&left), triangles });
        }
        left
    }

    /// The meshes of a stair's treads, nosings, coves and cut stringers ([`crate::stairs::treads::shaped`]), kept by `key`
    /// (all they are made of), or made by `make` and kept: so another stair's edit makes none of them again.
    pub(crate) fn treads(&self, key: u64, make: impl FnOnce() -> Vec<crate::stairs::Solid>) -> Arc<Vec<crate::stairs::Solid>> {
        if let Ok(kept) = self.treads.lock()
            && let Some(solids) = kept.solids.get(&key)
        {
            return Arc::clone(solids);
        }
        let made = Arc::new(make());
        let bytes = made.iter().map(crate::stairs::Solid::bytes).sum::<usize>();
        if let Ok(mut kept) = self.treads.lock() {
            if kept.bytes + bytes > TREADS_BYTES {
                *kept = KeptTreads::default();
            }
            if bytes <= TREADS_BYTES && kept.solids.insert(key, Arc::clone(&made)).is_none() {
                kept.bytes += bytes;
            }
        }
        made
    }

    /// Let go of the kept plans, tables, anchors, wall volumes, tags, framing and roofs' lines: what a model on its way into the undo history need
    /// not carry.
    pub(crate) fn forget(&self) {
        if let Ok(mut hosts) = self.revision_hosts.lock() {
            *hosts = None;
        }
        if let Ok(mut plans) = self.plans.lock() {
            *plans = None;
        }
        if let Ok(mut outlines) = self.outlines.lock() {
            *outlines = None;
        }
        if let Ok(mut tables) = self.tables.lock() {
            *tables = None;
        }
        if let Ok(mut anchors) = self.anchors.lock() {
            *anchors = None;
        }
        if let Ok(mut spots) = self.tag_spots.lock() {
            *spots = None;
        }
        if let Ok(mut volumes) = self.wall_volumes.lock() {
            *volumes = None;
        }
        if let Ok(mut tags) = self.level_tags.lock() {
            *tags = None;
        }
        if let Ok(mut lists) = self.plan_lists.lock() {
            *lists = None;
        }
        if let Ok(mut notes) = self.notes.lock() {
            *notes = None;
        }
        if let Ok(mut looks) = self.looks.lock() {
            looks.clear();
        }
        if let Ok(mut framing) = self.framing.lock() {
            *framing = None;
        }
        if let Ok(mut roofs) = self.roof_bounds.lock() {
            *roofs = None;
        }
        if let Ok(mut water) = self.water.lock() {
            *water = None;
        }
        if let Ok(mut lines) = self.fascia_lines.lock() {
            *lines = None;
        }
        if let Ok(mut unders) = self.roof_unders.lock() {
            *unders = None;
        }
        if let Ok(mut heights) = self.wall_heights.lock() {
            *heights = None;
        }
        if let Ok(mut weave) = self.weave.lock() {
            *weave = None;
        }
    }

    /// What is kept of `m`'s weave, of `m` as it is now, given to `f`; none if another thread broke it.
    fn weaving<T>(&self, m: &crate::model::Model, f: impl FnOnce(&mut KeptWeave) -> T) -> Option<T> {
        let mut now = self.weave.lock().ok()?;
        let of = m.elements.state();
        let is = |k: &KeptWeave| k.of == of && k.types.is_of(&m.types) && k.families.is_of(&m.families) && k.materials.is_of(&m.materials);
        if !now.as_ref().is_some_and(is) {
            *now = Some(KeptWeave {
                of,
                types: m.types.identity(),
                families: m.families.identity(),
                materials: m.materials.identity(),
                near: None,
                skins: HashMap::new(),
                triangles: 0,
                changes: HashMap::new(),
            });
        }
        now.as_mut().map(f)
    }

    /// Where the elements that cut each other by material are.
    pub(crate) fn near(&self, m: &crate::model::Model) -> Arc<crate::view3d::weave::Near> {
        if let Some(Some(near)) = self.weaving(m, |k| k.near.clone()) {
            return near;
        }
        let made = Arc::new(crate::view3d::weave::Near::of(m));
        self.weaving(m, |k| k.near = Some(Arc::clone(&made)));
        made
    }

    /// The skins of the element and the view `key` says, made by `make` where none are kept.
    pub(crate) fn skins(
        &self,
        m: &crate::model::Model,
        key: (Id, u64),
        make: impl FnOnce() -> Vec<crate::view3d::weave::Skin>,
    ) -> Arc<Vec<crate::view3d::weave::Skin>> {
        if let Some(Some(skins)) = self.weaving(m, |k| k.skins.get(&key).cloned()) {
            return skins;
        }
        // Out of the lock: making one asks this model for other things it keeps.
        let made = Arc::new(make());
        let n = made.iter().map(|s| s.tris.len()).sum::<usize>();
        self.weaving(m, |k| {
            if k.triangles + n > crate::view3d::weave::KEPT_TRIANGLES {
                k.skins.clear();
                k.triangles = 0;
            }
            if k.skins.insert(key, Arc::clone(&made)).is_none() {
                k.triangles += n;
            }
        });
        made
    }

    /// What element `id`'s layers gain and lose where elements cut each other by material, made by `make` where it isn't kept.
    pub(crate) fn changes(
        &self,
        m: &crate::model::Model,
        id: Id,
        make: impl FnOnce() -> crate::view3d::weave::Changes,
    ) -> Arc<crate::view3d::weave::Changes> {
        if let Some(Some(changes)) = self.weaving(m, |k| k.changes.get(&id).cloned()) {
            return changes;
        }
        let made = Arc::new(make());
        self.weaving(m, |k| k.changes.insert(id, Arc::clone(&made)));
        made
    }

    /// Lets go of the tops kept, for a test of what making them takes.
    #[cfg(test)]
    pub(crate) fn forget_tops(&self) {
        if let Ok(mut kept) = self.tops.lock() {
            *kept = Default::default();
        }
    }

    /// A toposolid's top, whole or cut, kept by `key` (what it is made of), or made by `make` and kept.
    pub(crate) fn top(&self, key: u64, make: impl FnOnce() -> Vec<crate::site::topo::Piece>) -> crate::site::pieces::Top {
        if let Ok(mut kept) = self.tops.lock()
            && let Some(top) = kept.get(key)
        {
            return top;
        }
        let made: crate::site::pieces::Top = Arc::new(make().into());
        if let Ok(mut kept) = self.tops.lock() {
            kept.put(key, Arc::clone(&made), made.len(), TOPS_KEPT, PIECES_KEPT);
        }
        made
    }

    /// A sloped ceiling worked out, kept by `key` (what it is made of), or made by `make` and kept.
    pub(crate) fn ceiling(&self, key: Vec<u64>, make: impl FnOnce() -> Result<crate::ceilings::Shape, String>) -> KeptCeiling {
        if let Ok(kept) = self.ceilings.lock()
            && let Some(shape) = kept.get(&key)
        {
            return shape.clone();
        }
        let made = make().map(Arc::new);
        if let Ok(mut kept) = self.ceilings.lock() {
            if kept.len() >= CEILINGS_KEPT {
                kept.clear();
            }
            kept.insert(key, made.clone());
        }
        made
    }

    /// The ground under toposolid `id`, kept while `made_of` (the toposolids and the levels as they are) is the same, or made by
    /// `make` and kept.
    pub(crate) fn ground(
        &self,
        id: Id,
        made_of: Vec<(Id, crate::ids::Revision)>,
        make: impl FnOnce() -> crate::site::ground::Ground,
    ) -> Arc<crate::site::ground::Ground> {
        if let Ok(kept) = self.grounds.lock()
            && let Some((of, ground)) = kept.get(&id)
            && *of == made_of
        {
            return Arc::clone(ground);
        }
        let made = Arc::new(make());
        if let Ok(mut kept) = self.grounds.lock() {
            if kept.len() >= GROUNDS_KEPT {
                kept.clear();
            }
            kept.insert(id, (made_of, Arc::clone(&made)));
        }
        made
    }

    /// What is kept of the toposurface of stamp `key`, or made by `make` and kept. Few are kept: each may be large.
    pub(crate) fn surface(&self, key: u64, make: impl FnOnce() -> crate::site::toposurface::Kept) -> Arc<crate::site::toposurface::Kept> {
        if let Ok(kept) = self.surfaces.lock()
            && let Some(surface) = kept.get(&key)
        {
            return Arc::clone(surface);
        }
        let made = Arc::new(make());
        if let Ok(mut kept) = self.surfaces.lock() {
            if kept.len() >= 8 {
                kept.clear();
            }
            kept.insert(key, Arc::clone(&made));
        }
        made
    }

    /// A shaped top's triangulation in plan, kept by `key` (what it is made of there), or made by `make` and kept.
    pub(crate) fn top_plan(&self, key: u64, make: impl FnOnce() -> Result<crate::triangulation::Triangulation, String>) -> KeptPlan {
        if let Ok(mut kept) = self.top_plans.lock()
            && let Some(kept) = kept.get(key)
        {
            return kept;
        }
        let made = Arc::new(make());
        if let Ok(mut kept) = self.top_plans.lock() {
            kept.put(key, Arc::clone(&made), made.as_ref().as_ref().map_or(1, |t| t.triangles.len()), TOPS_KEPT, PIECES_KEPT);
        }
        made
    }

    /// A shaped top's planes, kept by `key` (all it is made of), or made by `make` and kept.
    pub(crate) fn planes(&self, key: u64, make: impl FnOnce() -> Result<Vec<crate::model::Slope>, String>) -> KeptPlanes {
        if let Ok(mut kept) = self.planes.lock()
            && let Some(kept) = kept.get(key)
        {
            return kept;
        }
        let made = Arc::new(make());
        if let Ok(mut kept) = self.planes.lock() {
            kept.put(key, Arc::clone(&made), made.as_ref().as_ref().map_or(1, Vec::len), TOPS_KEPT, PIECES_KEPT);
        }
        made
    }

    /// The triangulation of a top whose outline and holes hash to `frame`: the last one of them changed by `edit` where it
    /// can be, else made by `make`; kept for the next change.
    pub(crate) fn net(
        &self,
        frame: u64,
        edit: impl FnOnce(&crate::triangulation::Net) -> Option<crate::triangulation::Net>,
        make: impl FnOnce() -> Result<crate::triangulation::Net, String>,
    ) -> Result<Arc<crate::triangulation::Net>, String> {
        let last = self.nets.lock().ok().and_then(|kept| kept.iter().find(|(f, _)| *f == frame).map(|(_, n)| Arc::clone(n)));
        let made = Arc::new(match last.as_deref().and_then(edit) {
            Some(net) => net,
            None => make()?,
        });
        if made.corners() >= NET_CORNERS
            && let Ok(mut kept) = self.nets.lock()
        {
            kept.retain(|(f, _)| *f != frame);
            if kept.len() >= NETS_KEPT {
                kept.remove(0);
            }
            kept.push((frame, Arc::clone(&made)));
        }
        Ok(made)
    }

    /// The pieces of shape `key` in its own axes, of families `families`: kept, or made by `make` and kept, as
    /// [`Derived::model_lines`] keeps its model lines. A component's own drawing keeps its shapes in [`Derived::shapes`].
    pub(crate) fn shape(
        &self,
        families: &crate::shared::Shared<BTreeMap<String, crate::family::Family>>,
        key: &crate::component_geometry::Key,
        make: impl FnOnce() -> Vec<crate::family::Piece>,
    ) -> Arc<crate::component_geometry::DefaultShape> {
        let made = || crate::component_geometry::DefaultShape::build(make);
        kept_lines(&self.made_shapes, families, key, made, |shape| {
            let points =
                |p: &crate::family::Piece| 72 * p.tris.len() + 16 * (p.outline.len() + p.holes.iter().map(Vec::len).sum::<usize>());
            shape.pieces().iter().map(|p| points(p) + 160).sum::<usize>() + key_text(key)
        })
    }

    /// The model lines of shape `key` in its own axes, of families `families`: kept, or made by `make`
    /// (a solve of its family's constraints) and kept.
    pub(crate) fn model_lines(
        &self,
        families: &crate::shared::Shared<BTreeMap<String, crate::family::Family>>,
        key: &crate::component_geometry::Key,
        make: impl FnOnce() -> Vec<crate::family::ModelLinePart>,
    ) -> Arc<Vec<crate::family::ModelLinePart>> {
        kept_lines(&self.model_lines, families, key, make, |lines| {
            size_of::<crate::family::ModelLinePart>() * lines.capacity() + key_text(key)
        })
    }

    /// The symbols shape `key` draws in elevations, in its own axes, as [`Derived::model_lines`] keeps its model lines.
    pub(crate) fn facing_lines(
        &self,
        families: &crate::shared::Shared<BTreeMap<String, crate::family::Family>>,
        key: &crate::component_geometry::Key,
        make: impl FnOnce() -> crate::family::elevation::FacingLines,
    ) -> Arc<crate::family::elevation::FacingLines> {
        kept_lines(&self.facing_lines, families, key, make, |lines| lines.bytes() + key_text(key))
    }

    /// The parts of shape `key` a dimension may measure to, in its own axes, as [`Derived::model_lines`] keeps its model lines.
    pub(crate) fn family_parts(
        &self,
        families: &crate::shared::Shared<BTreeMap<String, crate::family::Family>>,
        key: &crate::component_geometry::Key,
        make: impl FnOnce() -> crate::family_parts::Parts,
    ) -> Arc<crate::family_parts::Parts> {
        kept_lines(&self.family_parts, families, key, make, |parts| parts.bytes() + key_text(key))
    }

    /// What a plan cuts of column shape `key` in its own axes, of families `families`: kept, or made by `make` and kept, as
    /// [`Derived::model_lines`] keeps its model lines.
    pub(crate) fn column_cut(
        &self,
        families: &crate::shared::Shared<BTreeMap<String, crate::family::Family>>,
        key: &ColumnCutKey,
        make: impl FnOnce() -> crate::render::ColumnCut,
    ) -> Arc<crate::render::ColumnCut> {
        let make = || {
            #[cfg(test)]
            COLUMN_CUTS_MADE.with(|n| n.set(n.get() + 1));
            make()
        };
        kept_lines(&self.column_cuts, families, key, make, |cut| {
            let points = cut.rings.iter().map(|r| r.ring.len()).sum::<usize>()
                + cut.under.iter().map(|(_, o, h)| o.len() + h.iter().map(Vec::len).sum::<usize>()).sum::<usize>();
            16 * points + 80 * (cut.rings.len() + cut.under.len()) + key_text(&key.0)
        })
    }

    /// The look of model `m` (whose derived results these are) through graphics `own`: kept, brought up to date from the
    /// parent's by what changed, or made ([`crate::graphics::Look::made`]).
    pub(crate) fn look(&self, m: &crate::model::Model, own: &crate::graphics::Graphics) -> crate::graphics::Look {
        use crate::graphics::{Look, LookOf};
        let (token, version) = m.elements.state();
        if let Ok(kept) = self.looks.lock()
            && let Some((.., look)) = kept.iter().find(|(t, v, of, ..)| (*t, *v) == (token, version) && of.is(m, own))
        {
            return look.clone();
        }
        let from_parent = self
            .parent_looks
            .iter()
            .find(|(t, v, of, ..)| (*t, *v) == m.elements.base() && of.is(m, own))
            .and_then(|(.., looked, look)| look.updated(m, own, &m.elements.touched()?, *looked));
        let made = from_parent.unwrap_or_else(|| {
            #[cfg(test)]
            LOOKS_MADE.with(|n| n.set(n.get() + 1));
            Look::made(m, own)
        });
        if let Ok(mut kept) = self.looks.lock() {
            if kept.len() >= LOOKS {
                kept.remove(0);
            }
            kept.push((token, version, Arc::new(LookOf::of(m, own)), Look::looks_at_each(m, own), made.clone()));
        }
        made
    }

    /// The lookup of `elements` if it is made already: what asks only where it costs nothing.
    pub fn made(&self, elements: &Elements) -> Option<Arc<Lookup>> {
        let state = elements.state();
        self.current().filter(|(t, v, _)| (*t, *v) == state).map(|(_, _, l)| l)
    }

    /// The lookup of `elements`: kept, brought up to date from the parent's, or made.
    pub fn lookup(&self, elements: &Elements) -> Arc<Lookup> {
        let (token, version) = elements.state();
        let make = || match (&self.parent, elements.touched()) {
            (Some((t, v, parent)), Some(ids)) if (*t, *v) == elements.base() => parent.updated(elements, &ids),
            _ => Lookup::of(elements),
        };
        // Made under the lock, once, however many threads ask at once.
        let Ok(mut now) = self.now.lock() else { return Arc::new(make()) };
        if let Some((t, v, l)) = now.as_ref()
            && (*t, *v) == (token, version)
        {
            return Arc::clone(l);
        }
        let made = Arc::new(make());
        *now = Some((token, version, Arc::clone(&made)));
        made
    }
}

impl Derived {
    /// A copy that keeps shaped tops to itself: for shapes tried and let go, whose hundreds would push what is kept of the
    /// model's own out.
    pub(crate) fn aside(&self) -> Derived {
        Derived {
            tops: Default::default(),
            top_plans: Default::default(),
            planes: Default::default(),
            nets: Default::default(),
            ..self.clone()
        }
    }
}

impl Clone for Derived {
    /// For the model's copy: what it starts from, this one's lookup. It is the copy's to bring up to date, if its elements
    /// were cloned from the elements this lookup is of, as they were then.
    fn clone(&self) -> Derived {
        Derived {
            water: Mutex::new(None),
            now: Mutex::new(None),
            parent: self.current(),
            shafts: Mutex::new(None),
            flows: Mutex::new(None),
            index: Mutex::new(None),
            parent_index: Mutex::new(self.index.lock().ok().and_then(|i| i.clone())),
            ports: Mutex::new(None),
            parent_ports: Mutex::new(self.ports.lock().ok().and_then(|i| i.clone())),
            model_box: Mutex::new(None),
            plans: Mutex::new(None),
            outlines: Mutex::new(None),
            tables: Mutex::new(None),
            view_boxes: Mutex::new(None),
            revision_hosts: Mutex::new(None),
            anchors: Mutex::new(None),
            wall_volumes: Mutex::new(None),
            level_tags: Mutex::new(None),
            plan_lists: Mutex::new(None),
            window_units: Mutex::new(None),
            tag_spots: Mutex::new(None),
            notes: Mutex::new(None),
            snap_far: Arc::clone(&self.snap_far),
            looks: Mutex::new(Vec::new()),
            parent_looks: self.looks.lock().map(|l| l.clone()).unwrap_or_default(),
            shapes: self.shapes.clone(),
            made_shapes: Arc::clone(&self.made_shapes),
            model_lines: Arc::clone(&self.model_lines),
            facing_lines: Arc::clone(&self.facing_lines),
            family_parts: Arc::clone(&self.family_parts),
            column_cuts: Arc::clone(&self.column_cuts),
            component_index: self.component_index.clone(),
            schedule_rows: Arc::clone(&self.schedule_rows),
            framing: Mutex::new(None),
            tops: Arc::clone(&self.tops),
            grounds: Arc::clone(&self.grounds),
            top_plans: Arc::clone(&self.top_plans),
            planes: Arc::clone(&self.planes),
            nets: Arc::clone(&self.nets),
            surfaces: Arc::clone(&self.surfaces),
            roof_bounds: Mutex::new(None),
            fascia_lines: Mutex::new(None),
            roof_unders: Mutex::new(None),
            trusses: Arc::clone(&self.trusses),
            wall_heights: Mutex::new(None),
            profiles: Arc::clone(&self.profiles),
            ceilings: Arc::clone(&self.ceilings),
            grooved: Arc::clone(&self.grooved),
            treads: Arc::clone(&self.treads),
            roofs: Arc::clone(&self.roofs),
            creepers: Arc::clone(&self.creepers),
            weave: Mutex::new(None),
        }
    }
}

impl PartialEq for Derived {
    /// What a model derives is no part of what it is.
    fn eq(&self, _: &Derived) -> bool {
        true
    }
}

impl fmt::Debug for Derived {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Derived")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Session;
    use crate::sample::tower::{Plate, tower_on};
    use serde_json::json;

    #[test]
    fn removing_the_last_reference_or_rare_kind_removes_empty_lookup_buckets() {
        for (command, params) in
            [("text", json!({"view":100000,"at":[0,0],"text":"Only reference"})), ("section", json!({"start":[0,0],"end":[1000,0]}))]
        {
            let mut s = Session::new();
            let id = s.execute(command, &params).unwrap()["id"].as_u64().unwrap();
            let before = Lookup::of(&s.model.elements);
            let mut after = s.model.elements.clone();
            after.remove(id);
            let updated = before.updated(&after, &BTreeSet::from([id]));
            assert_eq!(updated, Lookup::of(&after), "remove only {command}");
            assert!(updated.referrers.values().all(|bucket| !bucket.is_empty()));
            assert!(updated.rare.values().all(|ids| !ids.is_empty()));
        }
    }

    #[test]
    fn a_lookup_brought_up_to_date_is_the_one_made_again() {
        let mut s = Session::new();
        s.reset(tower_on(Plate::SMALL, 1).unwrap(), None);
        let first = s.model.lookup();
        assert_eq!(*first, Lookup::of(&s.model.elements));
        let wall = first.walls().nth(5).unwrap();
        let door = s.model.elements.iter().find(|(_, e)| matches!(e, Element::Door(_))).map(|(id, _)| *id).unwrap();
        for (cmd, p) in [
            ("move", json!({"ids": [wall], "by": [100, 0]})),
            ("copy", json!({"ids": [wall], "by": [0, 50]})),
            ("delete", json!({"ids": [door]})),
            ("wall", json!({"points": [[1000, 1000], [2000, 1000]]})),
            ("undo", json!({})),
        ] {
            let was = s.model.lookup();
            s.execute(cmd, &p).unwrap();
            let kept = s.model.lookup();
            assert_eq!(*kept, Lookup::of(&s.model.elements), "after {cmd}");
            // Deletion, like the other local edits, shares the untouched lookup columns.
            assert!(kept.shares(&was), "after {cmd}");
        }
        // A level that moves moves its walls' heights: the lookup is made again.
        let level = s.model.levels()[0].0;
        let m = s.model_mut();
        if let Some(Element::Level(l)) = m.elements.get_mut(level) {
            l.elevation += 2500.0;
        }
        assert_eq!(*s.model.lookup(), Lookup::of(&s.model.elements), "after a level moved");
        // What points at a wall: its doors, windows and tags.
        let guid = s.model.elements.guid(wall).unwrap();
        let referrers: Vec<&str> =
            s.model.lookup().referrers(&guid).filter_map(|id| s.model.elements.get(id)).map(Element::category).collect();
        assert!(referrers.iter().all(|c| ["door", "window", "tag", "dimension", "room"].contains(c)), "{referrers:?}");
    }

    #[test]
    fn the_components_near_a_point_of_a_level_are_every_one_within_reach_that_every_element_gives() {
        let mut s = Session::new();
        s.reset(tower_on(Plate::SMALL, 2).unwrap(), None);
        let lookup = s.model.lookup();
        let levels: Vec<Guid> = s.model.levels().iter().map(|(id, _)| s.model.guid(*id)).collect();
        let mut found = 0;
        for level in &levels {
            for x in (-6000..=42_000).step_by(3700) {
                for y in (-6000..=42_000).step_by(4100) {
                    let p = crate::geom::P2(f64::from(x), f64::from(y));
                    for reach in [0.0, 100.0, 5100.0, 20_000.0, f64::INFINITY] {
                        let near = lookup.components_near(*level, p, reach);
                        let every: BTreeSet<Id> = s
                            .model
                            .elements
                            .iter()
                            .filter(|(_, e)| matches!(e, Element::Component(c) if c.level == *level && c.at.dist(p) <= reach))
                            .map(|(id, _)| *id)
                            .collect();
                        assert!(every.is_subset(&near), "{level:?} at {p:?} within {reach}");
                        assert!(
                            near.iter().all(|id| matches!(s.model.elements.get(*id), Some(Element::Component(c)) if c.level == *level))
                        );
                        found += every.len();
                    }
                }
            }
        }
        assert!(found > 100, "{found}");
    }

    #[test]
    fn a_wall_raised_past_its_top_level_by_its_top_offset_is_near_at_the_heights_it_reaches() {
        let mut s = Session::new();
        let level = s.model.levels()[0].0;
        // Its top 3 m over its top level, the level it stands on: it reaches from 0 to 3000.
        let made = s.execute("wall", &json!({"points": [[0, 0], [5000, 0]], "top_level": level, "top_offset": 3000})).unwrap();
        let wall = made["ids"][0].as_u64().or_else(|| made["id"].as_u64()).unwrap();
        let w = s.model.wall(wall).unwrap();
        assert_eq!((s.model.base_z(w), s.model.top_z(w)), (0.0, 3000.0));
        let near = s.model.lookup().walls_near_at(&[(axis_box(w), 2500.0, 2600.0)], 0.0);
        assert!(near.contains(&wall), "a wall 3 m tall isn't near at 2.5 m");
        assert_eq!(*s.model.lookup(), Lookup::of(&s.model.elements));
    }

    #[test]
    fn the_walls_near_a_wall_are_every_wall_its_ends_lie_on_and_that_end_on_it() {
        let m = tower_on(Plate::SMALL, 2).unwrap();
        let l = m.lookup();
        let walls: Vec<(Id, &crate::model::Wall)> = l.walls().filter_map(|id| Some((id, m.wall(id)?))).collect();
        let on = |p: crate::geom::P2, w: &crate::model::Wall| crate::walls::Axis::of(w).distance(p, 0.0) <= crate::model::TOL;
        let mut pairs = 0;
        for (a, wa) in &walls {
            let near = l.walls_near(axis_box(wa), 2.0 * crate::model::TOL);
            for (b, wb) in &walls {
                if a != b && (on(wb.start, wa) || on(wb.end, wa) || on(wa.start, wb) || on(wa.end, wb)) {
                    assert!(near.contains(b), "wall {b} meets wall {a} but isn't near it");
                    pairs += 1;
                }
            }
            // Near, not everything: a wall's tiles are its neighbourhood.
            assert!(near.len() < walls.len() / 2, "wall {a}: {} near of {}", near.len(), walls.len());
        }
        assert!(pairs > 500, "{pairs}");
    }

    #[test]
    fn the_walls_near_a_wall_at_its_heights_are_every_wall_it_meets_and_is_stacked_with() {
        let mut m = tower_on(Plate::SMALL, 4).unwrap();
        // One wall attached at its top: the lookup doesn't know how high it goes, so it is near at any height.
        let floor = m.elements.iter().find(|(_, e)| matches!(e, Element::Floor(_))).map(|(id, _)| m.guid(*id)).unwrap();
        let attached = m.lookup().walls().next().unwrap();
        if let Some(Element::Wall(w)) = m.elements.get_mut(attached) {
            w.attach_top = Some(floor);
        }
        let l = m.lookup();
        let walls: Vec<(Id, &crate::model::Wall)> = l.walls().filter_map(|id| Some((id, m.wall(id)?))).collect();
        let on = |p: crate::geom::P2, w: &crate::model::Wall| crate::walls::Axis::of(w).distance(p, 0.0) <= crate::model::TOL;
        let mut pairs = 0;
        for (a, wa) in &walls {
            let at = (axis_box(wa), m.base_z(wa), m.top_z(wa));
            let near = l.walls_near_at(&[at], 2.0 * crate::model::TOL);
            for (b, wb) in &walls {
                let meet = on(wb.start, wa) || on(wb.end, wa) || on(wa.start, wb) || on(wa.end, wb);
                if a != b && meet && crate::walls::stacked(&m, wa, wb) {
                    assert!(near.contains(b), "wall {b} meets wall {a} and is stacked with it, but isn't near it");
                    pairs += 1;
                }
            }
            // Near in height too: of the walls near in plan, those of the storeys about it.
            let plan = l.walls_near(axis_box(wa), 2.0 * crate::model::TOL);
            assert!(near.is_subset(&plan));
            assert!(near.len() * 3 < plan.len() * 2, "wall {a}: {} near of {} in plan", near.len(), plan.len());
        }
        assert!(pairs > 500, "{pairs}");
        // The attached wall, at any height in its tiles.
        let wa = m.wall(attached).unwrap();
        assert!(l.walls_near_at(&[(axis_box(wa), 1e6, 1e6 + 1.0)], 0.0).contains(&attached));
        assert!(!l.walls_near_at(&[(axis_box(wa), 1e6, 1e6 + 1.0)], 0.0).contains(&walls[1].0) || walls[1].0 == attached);
    }

    /// The Project Browser lists the legends, tables and note blocks, and the framing members, on every frame: the lookup keeps
    /// them by category, as it keeps the other kinds a project has few of, so that a tower's million elements aren't walked for
    /// them. Kept up to date as they come and go.
    #[test]
    fn the_lookup_keeps_a_projects_tables_and_framing_members_by_category() {
        let mut s = Session::new();
        let wall = s.execute("wall", &json!({"points": [[0, 0], [4000, 0]]})).unwrap()["ids"][0].as_u64().unwrap();
        s.execute("sheet", &json!({"name": "KD"})).unwrap();
        s.execute("legend", &json!({"sheet": "A101", "at": [20, 220], "category": "wall", "columns": ["Type"]})).unwrap();
        let notes = s.execute("note_block", &json!({"sheet": "A101", "at": [20, 120], "items": ["Install as drawn"]})).unwrap()["id"]
            .as_u64()
            .unwrap();
        s.execute("framing_system", &json!({"kind": "wall", "host": wall, "generate": true})).unwrap();
        let kept = |s: &Session, cat: &str| -> Vec<Id> {
            let look = s.model.lookup();
            assert!(s.model.derived.made(&s.model.elements).is_some(), "the lookup is made");
            look.rare(cat).collect()
        };
        let every = |s: &Session, cat: &str| -> Vec<Id> {
            s.model.elements.iter().filter(|(_, e)| e.category() == cat).map(|(id, _)| *id).collect()
        };
        for cat in ["table", "structuralframing"] {
            assert!(!every(&s, cat).is_empty(), "{cat}: some made");
            assert_eq!(kept(&s, cat), every(&s, cat), "{cat}");
            assert_eq!(s.model.rare(cat), every(&s, cat), "{cat}");
        }
        s.execute("delete", &json!({"ids": [notes]})).unwrap();
        assert_eq!(kept(&s, "table"), every(&s, "table"), "a table deleted goes");
    }
}
