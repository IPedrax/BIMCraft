//! A scene brought up to date after an edit: the triangles of the elements it touched made again, with those of what depends
//! on them, and every other element's kept as they were. [`Scene::new`] stays the whole computation the update is held to.
//!
//! What an element's triangles depend on, besides itself:
//! - what it points at and what points at it (`Element::refs`, `Lookup::referrers`): a door's wall, a wall's doors, a level's
//!   elements, a roof a wall is attached to;
//! - what touches it: a wall's joins, a slab cut by a shaft. Each element made again is compared with what the scene held, and
//!   only one that came out otherwise, or one the edit touched, makes those its box touches (grown a little) be made again, until
//!   none does;
//! - the library (types, materials, families) and the project's settings: an edit of those is a whole scene again.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use super::tris::Tris;
use super::{
    Faces, Finer, P3, Rgb, Scene, Shape, ShapeKey, Span, Tri, bounds, corner_normals, layered_omitting, local_surfaces, painted,
    pattern_frames, plane_of, rules_of, skins_for, whole_model,
};
use crate::component_geometry::{ComponentInstance, Components};
use crate::family::Fineness;
use crate::graphics::Plants;
use crate::ids::Changed;
use crate::model::{Element, Id, Model};

/// How far past an element's box another's must lie not to be touched by it, mm: more than a wall's join reaches past its faces.
pub(crate) const REACH: f64 = 10.0;

/// Past this share of the elements made again, the whole scene is made instead.
const MOST: usize = 4;

/// The rounds of making again before the whole scene is made instead: a chain of joins this long is a whole model's.
const ROUNDS: usize = 64;

impl Scene {
    /// The scene of `after`, this being `before`'s, made by what changed between them.
    pub fn update(&self, before: &Model, after: &Model) -> Scene {
        self.update_for_view(before, after, self.geometry_view.or(after.default_3d()))
    }

    /// Update the geometry for the view whose graphics the caller is showing.
    pub fn update_for_view(&self, before: &Model, after: &Model, view: Option<Id>) -> Scene {
        self.update_for_view_cancellable(before, after, view, &|| false).unwrap_or_else(|| Scene::new_for_view(after, view))
    }

    /// [`Scene::update`], none when `cancelled`.
    pub fn update_cancellable(&self, before: &Model, after: &Model, cancelled: &(dyn Fn() -> bool + Sync)) -> Option<Scene> {
        self.update_for_view_cancellable(before, after, self.geometry_view.or(after.default_3d()), cancelled)
    }

    /// [`Scene::update_for_view`], none when `cancelled`.
    pub fn update_for_view_cancellable(
        &self,
        before: &Model,
        after: &Model,
        view: Option<Id>,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Option<Scene> {
        let view = view.or(after.default_3d());
        let own = view.and_then(|id| crate::graphics::graphics_of(after, id)).cloned().unwrap_or_default();
        let omitted = crate::graphics::omitted_by_phase(after, &own);
        let shafts_not_cutting = crate::graphics::shafts_not_cutting(after, &own);
        // A phase change also re-reads every floor's and wall's composition, which no element edit names: the whole scene.
        let own_before = view.and_then(|id| crate::graphics::graphics_of(before, id)).cloned().unwrap_or_default();
        let phase_changed = crate::graphics::phase_of(before, &own_before) != crate::graphics::phase_of(after, &own)
            && [before, after].iter().any(|m| !m.composed_elements().is_empty());
        if self.geometry_view != view {
            return Scene::new_for_view_cancellable(after, view, cancelled);
        }
        let finer = self.finer_in(before, after);
        let remapped = self.finer_ids_changed(before, after, &finer);
        if remapped
            || omitted != self.omitted_by_phase
            || shafts_not_cutting != self.shafts_not_cutting
            || own.plants != self.plants
            || phase_changed
        {
            return Scene::new_for_view_at(after, view, finer, cancelled);
        }
        match self.made_again(before, after, cancelled) {
            Made::Some(made) => self.spliced(before, after, made, finer, cancelled),
            Made::Whole => Scene::new_for_view_at(after, view, finer, cancelled),
            Made::Cancelled => None,
        }
    }

    /// Chord bands follow component identities across model revisions.
    pub(super) fn finer_in(&self, before: &Model, after: &Model) -> Finer {
        self.finer
            .iter()
            .filter_map(|(&id, &at)| {
                let next = after.elements.id(before.elements.guid(id)?)?;
                matches!(after.elements.get(next), Some(Element::Component(_))).then_some((next, at))
            })
            .collect()
    }

    /// Rebuild when a refined component has moved to another id or its old id was reused.
    pub(super) fn finer_ids_changed(&self, before: &Model, after: &Model, next: &Finer) -> bool {
        next.keys().chain(self.finer.keys()).any(|&id| after.elements.guid(id).is_some_and(|guid| before.elements.guid(id) != Some(guid)))
    }

    /// The triangles of the named elements with the scene's view geometry and requested chord bands.
    pub(super) fn make_at(
        &self,
        m: &Model,
        elements: &[(Id, &Element)],
        index: &crate::walls::Index,
        finer: &Finer,
    ) -> HashMap<Id, Vec<Tri>> {
        let own = self.geometry_view.and_then(|id| crate::graphics::graphics_of(m, id)).cloned().unwrap_or_default();
        let phase = crate::graphics::phase_of(m, &own);
        if self.omitted_by_phase.is_empty() {
            element_tris(m, elements, index, &self.shafts_not_cutting, phase, (self.plants, finer))
        } else {
            let index = crate::walls::Index::new_omitting(m, Some(&self.omitted_by_phase));
            element_tris(m, elements, &index, &self.shafts_not_cutting, phase, (self.plants, finer))
        }
    }

    /// The elements of `after` whose triangles an edit from `before` changed, each made again.
    fn made_again(&self, before: &Model, after: &Model, cancelled: &(dyn Fn() -> bool + Sync)) -> Made<Vec<Tri>> {
        // Numbers past a card's planes and copies would need the whole scene numbered again.
        if self.table.next > u32::MAX as usize / 4 {
            return Made::Whole;
        }
        made_again(self, before, after, cancelled)
    }

    /// This scene with `made`'s elements' triangles in place of theirs, and every element of `after` that isn't any more taken
    /// out.
    pub(super) fn spliced(
        &self,
        before: &Model,
        after: &Model,
        mut made: HashMap<Id, Vec<Tri>>,
        mut finer: Finer,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Option<Scene> {
        let strokes = self.strokes_spliced(before, after, &made);
        let mut skins = self.skins.clone();
        for own in made.values() {
            skins_for(after, &mut skins, own);
        }
        let rules = rules_of(after, made.keys().copied());
        let mut table = self.table.clone();
        let n = self.tris.len() + made.values().map(Vec::len).sum::<usize>();
        let mut out = Parts {
            tris: Tris::default(),
            planes: Vec::with_capacity(n),
            smooth: Vec::with_capacity(n),
            faces: Faces(Vec::with_capacity(n)),
            placements: Vec::with_capacity(self.placements.len()),
            spans: Vec::with_capacity(self.spans.len()),
        };
        let mut keys = self.shape_keys.clone();
        let mut shapes = self.shapes.clone();
        let mut shared = self.shared.clone();
        for (n, (id, e)) in after.elements.iter().enumerate() {
            if n % 4096 == 0 && cancelled() {
                return None;
            }
            let start = out.tris.len();
            let mut laid = None;
            if let Some(own) = made.remove(id) {
                laid = super::lay::laid(after, *id, &own);
                let faces: Vec<&'static str> = own.iter().map(|t| rules.get(&t.owner).map_or("", |r| r.face(&t.p))).collect();
                out.smooth.extend(corner_normals(&own).into_iter().map(|n| shared.normals(n)));
                let codes = Faces::from_iter(faces).0;
                out.planes.extend(own.iter().zip(&codes).map(|(t, f)| plane_of(t, table.assign_as(t, *f))));
                out.faces.extend_codes(&codes);
                let at = finer.get(id).copied().unwrap_or_default();
                let copies = copies_in(after, (*id, e), (self.plants, at), &own, (&mut keys, &mut shapes));
                // Its copies held once, as a whole scene holds them.
                let len = own.len();
                out.tris.extend_from(&Tris::compact(own, &copies, &shapes, &mut shared), 0..len);
                out.placements.extend(copies.into_iter().map(|(first, copy)| (start + first, copy)));
            } else if let Some(span) = self.span(*id) {
                let at = span.at.clone();
                out.tris.extend_from(&self.tris, at.clone());
                out.planes.extend_from_slice(self.planes.get(at.clone())?);
                out.smooth.extend_from_slice(self.smooth.get(at.clone())?);
                out.faces.extend_codes(self.faces.codes(at.clone())?);
                // In the scene's order, so an element's copies are together however many it has.
                let from = self.placements.partition_point(|(first, _)| *first < at.start);
                for (first, copy) in self.placements.get(from..).unwrap_or_default().iter().take_while(|(first, _)| *first < at.end) {
                    out.placements.push((first - at.start + start, *copy));
                }
                out.spans.push(Span { id: *id, at: start..out.tris.len(), bounds: span.bounds, laid: span.laid.clone() });
                continue;
            }
            let end = out.tris.len();
            if end > start {
                let bounds = bounds(out.tris.get(start..end).unwrap_or_default().iter().flat_map(|t| t.p)).unwrap_or_default();
                out.spans.push(Span { id: *id, at: start..end, bounds, laid });
            }
        }
        out.tris.shrink_to_fit();
        let (masses, levels, scans) = whole_model(after, &out.spans);
        finer.retain(|id, _| out.spans.binary_search_by_key(id, |s| s.id).is_ok());
        let changed_bands = finer != self.finer;
        Some(
            Scene {
                finer,
                refinable: self.refinable,
                geometry_view: self.geometry_view,
                omitted_by_phase: self.omitted_by_phase.clone(),
                plants: self.plants,
                shafts_not_cutting: self.shafts_not_cutting.clone(),
                tris: out.tris,
                planes: out.planes,
                smooth: out.smooth,
                faces: Arc::new(out.faces),
                shared,
                skins,
                frames: pattern_frames(after),
                edges: std::sync::OnceLock::new(),
                near: std::sync::OnceLock::new(),
                masses,
                grounds: super::grounds_of(after),
                shadows: super::shadow::Kept::default(),
                levels,
                boxes: super::scope_boxes(after),
                scans,
                strokes,
                placements: out.placements,
                shapes,
                shape_keys: keys,
                spans: out.spans,
                table,
            }
            .compact_fine_shapes(changed_bands),
        )
    }

    /// The model lines of `after`: those of the elements made again (`made`) made again too, every other's kept, in the
    /// elements' order as [`super::strokes_of`] has them.
    fn strokes_spliced(&self, before: &Model, after: &Model, made: &HashMap<Id, Vec<Tri>>) -> Vec<super::Stroke> {
        let mut kept: HashMap<Id, Vec<super::Stroke>> = HashMap::new();
        for st in &self.strokes {
            kept.entry(st.owner).or_default().push(st.clone());
        }
        if kept.is_empty() && !super::has_strokes(after) {
            return Vec::new();
        }
        let shafts = super::shafts_redrawn(before, after, made.keys());
        let mut out = Vec::new();
        for (id, e) in after.elements.iter() {
            if made.contains_key(id) || shafts.contains(id) {
                super::strokes_of_element(after, *id, e, &mut out);
            } else if let Some(own) = kept.remove(id) {
                out.extend(own);
            }
        }
        super::strokes_drawn(after, self.plants, out)
    }

    /// The box round element `id`'s triangles.
    #[cfg(test)]
    pub(crate) fn span_box(&self, id: Id) -> Option<[P3; 2]> {
        self.span(id).map(|s| s.bounds)
    }

    /// Where element `id`'s triangles are.
    pub(super) fn span(&self, id: Id) -> Option<&Span> {
        let k = self.spans.binary_search_by_key(&id, |s| s.id).ok()?;
        self.spans.get(k)
    }
}

/// What a view keeps of each element, made of the model and brought up to date by [`made_again`]: a scene's triangles, a
/// section's solids.
pub(crate) trait Kept {
    /// What it holds of one element.
    type Of: Default;
    /// Where what it holds of `id` is, if anything.
    fn bounds(&self, id: Id) -> Option<[P3; 2]>;
    /// The elements it holds something of that touch one of `boxes`.
    fn touching(&self, boxes: &[[P3; 2]]) -> BTreeSet<Id>;
    /// The elements of `after` that it holds nothing of though they could have something: what touches one may give it some.
    fn empty(&self, after: &Model) -> Vec<Id> {
        after.elements.iter().filter(|(id, e)| draws(e) && self.bounds(**id).is_none()).map(|(id, _)| *id).collect()
    }
    /// What it would hold of `elements`, of `m`, each as the whole computation makes it.
    fn make(&self, m: &Model, elements: &[(Id, &Element)], index: &crate::walls::Index) -> HashMap<Id, Self::Of>;
    /// Whether `made` (none: nothing) isn't what it holds of `id`.
    fn differs(&self, id: Id, made: Option<&Self::Of>) -> bool;
    /// Where `made` is.
    fn bounds_of(made: &Self::Of) -> Option<[P3; 2]>;
}

/// The elements of `after` an edit from `before` reaches in what `kept` holds, each made again: what the edit touched, with what
/// points at it and what it points at, and what touches (grown by [`REACH`]) one that came out otherwise, until none does.
pub(crate) fn made_again<K: Kept>(kept: &K, before: &Model, after: &Model, cancelled: &(dyn Fn() -> bool + Sync)) -> Made<K::Of> {
    let Changed::Ids(changed) = after.changed_since(before) else { return Made::Whole };
    let (old, new) = (before.lookup(), after.lookup());
    // The walls' and runs' index kept with the model, brought up to date from the one before by what changed.
    let index = after.wall_index();
    // A freestanding instance cannot join a wall or change another solid just by being nearby.
    // Check both snapshots: a removed reference or a void still needs propagation.
    let independent = |m: &Model, id: Id| {
        let Some(Element::Component(c)) = m.elements.get(id) else { return false };
        c.host.is_none()
            && c.adaptive.is_none()
            && c.panel.is_none()
            && c.void_cuts.is_empty()
            && m.families.get(&c.family).is_some_and(|f| !f.cut_with_voids_when_loaded)
            && m.lookup().referrers(&m.guid(id)).next().is_none()
    };
    if !changed.is_empty()
        && changed.len() <= 32
        && changed
            .iter()
            .all(|&id| before.elements.guid(id) == after.elements.guid(id) && independent(before, id) && independent(after, id))
    {
        if cancelled() {
            return Made::Cancelled;
        }
        let elements: Vec<_> = changed.iter().filter_map(|&id| Some((id, after.elements.get(id)?))).collect();
        let mut made = kept.make(after, &elements, &index);
        for id in changed {
            made.entry(id).or_default();
        }
        return Made::Some(made);
    }
    let index_before = after.material_priorities.then(|| before.wall_index());
    let thickest =
        [before, after].iter().flat_map(|m| m.types.wall.values().map(|t| t.thickness)).filter(|t| t.is_finite()).fold(0.0, f64::max);
    let of_fascias = fascias_near(before, after, &changed, thickest);
    // What it holds nothing of yet that could have something: what touches it may give it some.
    let empty = kept.empty(after);
    let mut made: HashMap<Id, K::Of> = HashMap::new();
    // What is to be made next: what the edit touched, then what touches what came out otherwise.
    let mut pending: BTreeSet<Id> = changed.iter().copied().chain(of_fascias).collect();
    // A pipe that follows ground the edit touched moved with it, though nothing of its own changed.
    pending.extend(crate::irrigation::follow::followers(after, &changed));
    // What came out otherwise in the round before, whose pointers either way are made in this one.
    // A change confined to inserts still changes the wall's cut and possibly its framing.
    // The positions of the other inserts depend on their host, not on its other openings.
    let only_inserts = !changed.is_empty()
        && changed.iter().all(|&id| {
            matches!(
                (before.elements.get(id), after.elements.get(id)),
                (Some(Element::Window(a) | Element::Door(a)), Some(Element::Window(b) | Element::Door(b)))
                    if a.host == b.host && after.wall(b.host).is_some()
            )
        });
    let mut moved: Vec<Id> = Vec::new();
    for _ in 0..ROUNDS {
        if pending.is_empty() && moved.is_empty() {
            return Made::Some(made);
        }
        if cancelled() {
            return Made::Cancelled;
        }
        // With what points at it, either way.
        let mut wanted: BTreeSet<Id> = BTreeSet::new();
        wanted.extend(pending.iter().copied());
        for &id in pending.iter().chain(&moved) {
            for (m, lookup) in [(before, &old), (after, &new)] {
                let Some(e) = m.elements.get(id) else { continue };
                if let Some(g) = m.elements.guid(id) {
                    wanted.extend(lookup.referrers(&g));
                }
                wanted.extend(e.refs().iter().filter_map(|g| after.elements.id(*g)));
            }
        }
        if only_inserts {
            wanted.retain(|&id| changed.contains(&id) || !matches!(after.elements.get(id), Some(Element::Window(_) | Element::Door(_))));
        }
        let fresh: Vec<(Id, &Element)> =
            wanted.iter().filter(|id| !made.contains_key(id)).filter_map(|id| Some((*id, after.elements.get(*id)?))).collect();
        if (made.len() + fresh.len()) * MOST > after.elements.len().max(1) {
            return Made::Whole;
        }
        let mut own = kept.make(after, &fresh, &index);
        // Where what came out otherwise was and is: what the edit touched (gone, too) and what was made unlike before.
        let mut regions: Vec<[P3; 2]> = Vec::new();
        let mut cut_targets = Vec::new();
        moved = Vec::new();
        for id in wanted.iter().filter(|id| !made.contains_key(id)) {
            // What it cuts by its material may be hidden in it, cut out by another.
            regions.extend(super::weave::moved((before, index_before.as_deref()), (after, Some(&index)), *id));
            let now = own.get(id);
            // Nor does what touches a creeper answer to it: its own edit makes it alone again.
            let creeper = |m: &Model| m.elements.get(*id).is_none_or(|e| matches!(e, Element::Creeper(_)));
            if creeper(before) && creeper(after) {
                continue;
            }
            if changed.contains(id) || kept.differs(*id, now) {
                regions.extend(kept.bounds(*id));
                regions.extend(now.and_then(K::bounds_of));
                regions.extend(shaft_reach(before, *id));
                regions.extend(shaft_reach(after, *id));
                moved.push(*id);
            } else if cut_tool_moved(before, after, *id)
                && let Some(g) = after.elements.guid(*id)
            {
                // A level or work plane can move a void without changing the cutter's own triangles or stored element.
                cut_targets.extend(
                    new.referrers(&g)
                        .filter(|target| after.elements.get(*target).and_then(Element::void_cuts).is_some_and(|cuts| cuts.contains(&g))),
                );
            } else if after.elements.get(*id).is_some_and(Element::joinable)
                && let Some(g) = after.elements.guid(*id)
            {
                // A join cuts with the original solid. It can move even if another cut hides the
                // entire solid. Compare those meshes only for joins we have not reached already.
                let mut targets = new
                    .referrers(&g)
                    .filter(|target| {
                        !made.contains_key(target)
                            && !wanted.contains(target)
                            && after.elements.get(*target).is_some_and(|e| e.joined_by().contains(&g))
                    })
                    .peekable();
                if targets.peek().is_some()
                    && super::own_meshes(before, *id, Some(&before.wall_index())) != super::own_meshes(after, *id, Some(&index))
                {
                    cut_targets.extend(targets);
                }
            }
        }
        // Gone, it was made as nothing.
        for id in &wanted {
            if !made.contains_key(id) {
                made.insert(*id, own.remove(id).unwrap_or_default());
            }
        }
        let grown: Vec<[P3; 2]> = regions.iter().map(|[lo, hi]| [lo.map(|v| v - REACH), hi.map(|v| v + REACH)]).collect();
        pending = kept.touching(&grown);
        pending.extend(cut_targets);
        // A wall joins another whose location line comes within the thickest wall's thickness of its end, which its own
        // box, cut back at a join, may be farther from.
        let near: Vec<([f64; 4], f64, f64)> = regions.iter().map(|[lo, hi]| ([lo[0], lo[1], hi[0], hi[1]], lo[2], hi[2])).collect();
        if !near.is_empty() {
            pending.extend(old.walls_near_at(&near, thickest + REACH));
            pending.extend(new.walls_near_at(&near, thickest + REACH));
        }
        if !grown.is_empty() {
            pending.extend(empty.iter().copied());
        }
        // What touches a creeper never changes its leaves: nothing cuts it, joins it or carries it. Only its own edit makes it again.
        pending.retain(|id| !made.contains_key(id) && !matches!(after.elements.get(*id), Some(Element::Creeper(_))));
    }
    Made::Whole
}

/// The roofs whose fascias may end elsewhere since `before` for what `changed` near them, though it didn't touch them: a level
/// return ends on whatever wall stands behind it, a horizontal cut on whatever low roof lies under its foot. Of them all, only
/// those a changed wall or roof is, or was, near.
pub(crate) fn fascias_near(before: &Model, after: &Model, changed: &BTreeSet<Id>, thickest: f64) -> Vec<Id> {
    use crate::fascia::{level, rake};
    let roofs: Vec<(Id, &crate::model::Roof, bool, bool)> = after
        .rare("roof")
        .into_iter()
        .filter_map(|id| match after.elements.get(id)? {
            e @ Element::Roof(r) => Some((id, r, level::seeks_a_wall(e), rake::lands(e))),
            _ => None,
        })
        .filter(|(_, _, seeks, lands)| *seeks || *lands)
        .collect();
    if roofs.is_empty() {
        return Vec::new();
    }
    let models = [before, after];
    // What the edit touched, with what stands on a level or against a roof it moved.
    let mut touched = changed.clone();
    for (m, id) in models.iter().flat_map(|m| changed.iter().map(move |id| (*m, *id))) {
        if let (Some(Element::Level(_) | Element::Roof(_)), Some(g)) = (m.elements.get(id), m.elements.guid(id)) {
            touched.extend(m.lookup().referrers(&g));
        }
    }
    let low: Vec<[f64; 4]> = models
        .iter()
        .flat_map(|m| touched.iter().filter_map(|id| m.elements.get(*id)))
        .filter_map(|e| match e {
            Element::Roof(o) => Some(crate::geom::ring_box(&o.boundary, REACH)),
            _ => None,
        })
        .collect();
    let meet = |a: &[f64; 4], b: &[f64; 4]| a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3];
    let wall = |id: &Id| models.iter().any(|m| m.wall(*id).is_some());
    let walls = touched.iter().any(wall);
    // A wall joined to one that changed is cut otherwise at the join, so as far again as a wall is thick.
    let grow = 2.0 * thickest + REACH;
    let near_a_wall = |r: &crate::model::Roof| {
        let b = crate::geom::ring_box(&r.boundary, level::PAST_EDGE);
        walls && models.iter().any(|m| m.lookup().walls_near(b, grow).iter().any(|id| touched.contains(id)))
    };
    roofs
        .into_iter()
        .filter(|(_, r, seeks, lands)| {
            let b = crate::geom::ring_box(&r.boundary, 0.0);
            (*lands && low.iter().any(|o| meet(o, &b))) || (*seeks && near_a_wall(r))
        })
        .map(|(id, ..)| id)
        .collect()
}

/// A project cutting component's authored voids follow its placement even when the component draws no solid.
fn cut_tool_moved(before: &Model, after: &Model, id: Id) -> bool {
    let (Some(Element::Component(was)), Some(Element::Component(now))) = (before.elements.get(id), after.elements.get(id)) else {
        return false;
    };
    after.families.get(&now.family).is_some_and(|f| f.cut_with_voids_when_loaded)
        && before.component_placement(was) != after.component_placement(now)
}

impl Kept for Scene {
    type Of = Vec<Tri>;
    fn bounds(&self, id: Id) -> Option<[P3; 2]> {
        self.span(id).map(|s| s.bounds)
    }
    fn touching(&self, boxes: &[[P3; 2]]) -> BTreeSet<Id> {
        let reach = Reach::of(boxes);
        self.spans.iter().filter(|s| reach.touches(&s.bounds)).map(|s| s.id).collect()
    }
    fn make(&self, m: &Model, elements: &[(Id, &Element)], index: &crate::walls::Index) -> HashMap<Id, Vec<Tri>> {
        self.make_at(m, elements, index, &self.finer)
    }
    fn differs(&self, id: Id, made: Option<&Vec<Tri>>) -> bool {
        let was = self.span(id).and_then(|s| self.tris.get(s.at.clone())).unwrap_or_default();
        was != made.map(Vec::as_slice).unwrap_or_default()
    }
    fn bounds_of(made: &Vec<Tri>) -> Option<[P3; 2]> {
        bounds(made.iter().flat_map(|t| t.p))
    }
}

/// Boxes, in a coarse grid of cells, so whether a box touches one of them asks only those in the cells it is in.
pub(crate) struct Reach<'a> {
    boxes: &'a [[P3; 2]],
    cells: HashMap<[i64; 3], Vec<usize>>,
    /// Those over too many cells to list in each: asked of every box.
    everywhere: Vec<usize>,
}

impl<'a> Reach<'a> {
    /// A cell's side, mm: a storey.
    const CELL: f64 = 4000.0;
    /// The most cells a box is listed in.
    const MOST: i64 = 4096;

    /// The cells a box is in, or none where they are too many (or it isn't finite).
    pub(crate) fn cells([lo, hi]: &[P3; 2]) -> Option<[std::ops::RangeInclusive<i64>; 3]> {
        let at = |v: f64| (v / Self::CELL).floor();
        let (a, b) = (lo.map(at), hi.map(at));
        if !a.iter().chain(&b).all(|v| v.is_finite() && v.abs() < 1e12) {
            return None;
        }
        let (a, b) = (a.map(|v| v as i64), b.map(|v| v as i64));
        let count = (0..3).try_fold(1i64, |n, k| n.checked_mul(b[k] - a[k] + 1))?;
        (count <= Self::MOST).then(|| std::array::from_fn(|k| a[k]..=b[k]))
    }

    fn of(boxes: &'a [[P3; 2]]) -> Reach<'a> {
        let mut out = Reach { boxes, cells: HashMap::new(), everywhere: Vec::new() };
        for (n, b) in boxes.iter().enumerate() {
            match Self::cells(b) {
                Some([xs, ys, zs]) => {
                    for x in xs {
                        for y in ys.clone() {
                            for z in zs.clone() {
                                out.cells.entry([x, y, z]).or_default().push(n);
                            }
                        }
                    }
                }
                None => out.everywhere.push(n),
            }
        }
        out
    }

    /// Whether `b` touches one of the boxes.
    fn touches(&self, b: &[P3; 2]) -> bool {
        let meets = |n: &usize| self.boxes.get(*n).is_some_and(|g| (0..3).all(|k| b[0][k] <= g[1][k] && g[0][k] <= b[1][k]));
        if self.everywhere.iter().any(meets) {
            return true;
        }
        match Self::cells(b) {
            Some([xs, ys, zs]) => xs
                .into_iter()
                .any(|x| ys.clone().any(|y| zs.clone().any(|z| self.cells.get(&[x, y, z]).is_some_and(|ns| ns.iter().any(meets))))),
            None => self.boxes.iter().enumerate().any(|(n, _)| meets(&n)),
        }
    }
}

/// What making again found.
pub(crate) enum Made<T> {
    Some(HashMap<Id, T>),
    Whole,
    Cancelled,
}

/// A scene's lists, gathered element by element.
#[derive(Default)]
struct Parts {
    tris: Tris,
    planes: Vec<u32>,
    smooth: Vec<Option<Arc<[P3; 3]>>>,
    faces: Faces,
    placements: Vec<(usize, ComponentInstance)>,
    spans: Vec<Span>,
}

/// Whether the scene makes triangles of an element of this kind.
pub(crate) fn draws(e: &Element) -> bool {
    e.run().is_some()
        || matches!(
            e,
            Element::Wall(_)
                | Element::Floor(_)
                | Element::Ceiling(_)
                | Element::Roof(_)
                | Element::Column(_)
                | Element::StructuralColumn(_)
                | Element::Footing(_)
                | Element::FramingMember(_)
                | Element::FramingSystem(_)
                | Element::Rebar(_)
                | Element::Mass(_)
                | Element::Toposolid(_)
                | Element::Soffit(_)
                | Element::Downspout(_)
                | Element::Truss(_)
                | Element::Connection(_)
                | Element::Toposurface(_)
                | Element::PropertyLine(_)
                | Element::Component(_)
                | Element::Stair(_)
                | Element::Ramp(_)
                | Element::Railing(_)
                | Element::Door(_)
                | Element::Window(_)
        )
}

/// Where shaft `id` cuts, in `m`: its plan box over its span.
fn shaft_reach(m: &Model, id: Id) -> Option<[P3; 2]> {
    if !matches!(m.elements.get(id), Some(e) if e.category() == "shaft") {
        return None;
    }
    let shafts = m.derived.shafts(&m.elements, || m.shaft_table());
    let s = shafts.iter().find(|s| s.id == id)?;
    Some([[s.plan[0], s.plan[1], s.bottom], [s.plan[2], s.plan[3], s.top]])
}

/// The triangles of `elements`, each element's as the whole scene makes them: painted, its curves numbered its own.
fn element_tris(
    m: &Model,
    elements: &[(Id, &Element)],
    index: &crate::walls::Index,
    shafts_not_cutting: &BTreeSet<Id>,
    phase: Option<&str>,
    draw: (Plants, &Finer),
) -> HashMap<Id, Vec<Tri>> {
    let made = |chunk: &[(Id, &Element)]| {
        let mut tris = Vec::new();
        for solid in super::solids_in_finer(m, chunk, Some(index), Some(shafts_not_cutting), phase, draw)
            .into_iter()
            .flat_map(|s| layered_omitting(m, s, Some(shafts_not_cutting), phase))
        {
            solid.tris(&mut tris);
        }
        tris
    };
    // Many, on the render threads as the whole scene makes them.
    let tris: Vec<Tri> = match (elements.len() >= 1000).then(super::render_pool).flatten() {
        Some(pool) => {
            use rayon::prelude::*;
            pool.install(|| elements.par_chunks(128).map(made).collect::<Vec<_>>()).into_iter().flatten().collect()
        }
        None => made(elements),
    };
    let rules = rules_of(m, elements.iter().map(|(id, _)| *id));
    let mut tris = tris;
    let faces: Vec<&'static str> = tris.iter().map(|t| rules.get(&t.owner).map_or("", |r| r.face(&t.p))).collect();
    painted(m, &mut tris, &faces);
    let mut out: HashMap<Id, Vec<Tri>> = HashMap::new();
    for t in tris {
        out.entry(t.owner).or_default().push(t);
    }
    for own in out.values_mut() {
        local_surfaces(own);
    }
    out
}

/// The copies of shapes element `id` is, as the whole scene finds them, each with where it starts among the element's
/// triangles: a component's of its family's, a round run's of its material's tube, a curtain wall's parts; a shape one is the
/// first of is added.
fn copies_of(
    m: &Model,
    (id, e): (Id, &Element),
    (drawn, at): (Plants, Fineness),
    keys: &mut HashMap<ShapeKey, usize>,
    shapes: &mut Vec<Shape>,
) -> Vec<(usize, ComponentInstance)> {
    if let Element::Wall(w) = e {
        return if crate::curtain::pattern(m, w).is_some() { super::curtain_copies(m, id, w, keys, shapes) } else { Vec::new() };
    }
    // A creeper's leaves, one after another: each a copy of one of a few shapes, which its creepers of one material share.
    if let Element::Creeper(x) = e {
        if drawn == Plants::None {
            return Vec::new();
        }
        let low = crate::site::creeper::low_poly(m, x);
        let (tones, foliage) = crate::site::creeper::tones(m, x);
        let (foliage, Rgb(r, g, b)) = (foliage.unwrap_or_default(), tones[1]);
        // Each of its shapes looked for once, not for every leaf.
        let mut found: BTreeMap<usize, (usize, usize)> = BTreeMap::new();
        let mut first = 0;
        let mut out = crate::site::creeper::copies(m, id, x, &m.creeper_leaves(id), low)
            .into_iter()
            .map(|copy| {
                let &mut (shape, len) = found.entry(copy.shape).or_insert_with(|| {
                    let key = ShapeKey::Leaf(foliage.to_string(), [r, g, b], low, copy.shape);
                    let at = *keys.entry(key).or_insert_with(|| {
                        shapes.push(crate::site::creeper::shape(low, copy.shape).into_iter().map(|(t, _)| t).collect());
                        shapes.len() - 1
                    });
                    (at, shapes.get(at).map_or(0, |s| s.len()))
                });
                first += len;
                (first - len, ComponentInstance { shape, ..copy })
            })
            .collect::<Vec<_>>();
        out.retain(|(_, c)| c.solid());
        return out;
    }
    // A planting area's plants or a hedge's, one after another: each a copy of its type's shape at its size.
    if let Some(bed) = crate::site::planting::Bed::of(e) {
        let plants = crate::site::planting::plants(m, &bed);
        if plants.len() > crate::site::planting::MAX_SHAPES {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(plants.len());
        let mut first = 0;
        for c in &plants {
            let key = ShapeKey::Family(crate::component_geometry::SharedComponents::key(m, c), None, Fineness::DEFAULT);
            let shape = match keys.get(&key) {
                Some(n) => *n,
                None => {
                    shapes.push(component_shape(m, c, drawn, Fineness::DEFAULT));
                    keys.insert(key, shapes.len() - 1);
                    shapes.len() - 1
                }
            };
            out.push((first, ComponentInstance::placed(id, shape, &m.component_placement(c))));
            first += shapes.get(shape).map_or(0, |shape| shape.len());
        }
        return out;
    }
    if crate::routing::preference::routed(e).is_some() {
        return tubes_of(m, id, e, keys, shapes);
    }
    copy_of(m, (id, e), (drawn, at), keys, shapes).map(|copy| (0, copy)).into_iter().collect()
}

/// The triangles of the shape component `c` is a copy of, in its own axes, as the scene makes them.
fn component_shape(m: &Model, c: &crate::model::Component, drawn: Plants, at: Fineness) -> Shape {
    if at != Fineness::DEFAULT {
        return Components::new(m).local_at(c, at).iter().flat_map(|p| p.tris.iter().copied()).collect();
    }
    let low = (drawn == Plants::LowPoly).then(|| crate::plants::lowpoly::local(m, c)).flatten();
    low.map_or_else(|| m.component_shown_pieces(c).iter().flat_map(|p| p.tris.iter().copied()).collect(), |low| low.tris.into())
}

/// The two copies a round routed run is, one after the other as its solids are: its hollow tube, seen at Fine, and its solid
/// one, seen at the other levels. A conduit bent in the run is more than one tube, and a mitred end is its own: their own
/// triangles, as [`copies_in`] finds.
fn tubes_of(
    m: &Model,
    id: Id,
    e: &Element,
    keys: &mut HashMap<ShapeKey, usize>,
    shapes: &mut Vec<Shape>,
) -> Vec<(usize, ComponentInstance)> {
    let (Some(t), Some(g)) = (m.run_type(e), m.run_geom(e)) else { return Vec::new() };
    if !g.round
        || e.run().is_some_and(|r| r.follow.is_some())
        || (matches!(e, Element::Conduit(_)) && crate::routing::carriers::bends(m, id).iter().any(Option::is_some))
    {
        return Vec::new();
    }
    let colour = m.system_colour(e).or_else(|| m.materials.get(&t.material).map(|x| x.color)).unwrap_or_default();
    let k = crate::routing::shape::bore(m, e, g.width);
    let place = crate::routing::fitting::drawn(m, id, &g).0;
    let mut out = Vec::with_capacity(2);
    let mut first = 0;
    for bore in [(k * 1000.0).round() as u32, 0] {
        let shape = *keys.entry(ShapeKey::Tube(t.material.clone(), bore, colour)).or_insert_with(|| {
            shapes.push(if bore == 0 { crate::runs::unit_tube().0 } else { crate::routing::shape::unit_hollow(k).0 }.into());
            shapes.len() - 1
        });
        out.push((first, place.tube_place(id, shape)));
        first += shapes.get(shape).map_or(0, |shape| shape.len());
    }
    out.retain(|(_, c)| c.solid());
    out
}

/// The one copy a component or a round run is.
fn copy_of(
    m: &Model,
    (id, e): (Id, &Element),
    (drawn, at): (Plants, Fineness),
    keys: &mut HashMap<ShapeKey, usize>,
    shapes: &mut Vec<Shape>,
) -> Option<ComponentInstance> {
    match e {
        // A placed cut depends on the cutter as well as the component. Keep the actual triangles on an edit.
        Element::Component(c) if !c.void_cuts.is_empty() => None,
        Element::Component(c) => {
            // Its forms at each detail level (a tray's fitting's) are more than one shape, seen one at a time.
            if m.families.get(&c.family).and_then(|f| f.routing.as_ref()).is_some_and(|r| r.carrier == crate::routing::Carrier::CableTray) {
                return None;
            }
            let key = ShapeKey::Family(crate::component_geometry::SharedComponents::key(m, c), m.system_colour(e), at);
            let shape = match keys.get(&key) {
                Some(n) => *n,
                None => {
                    shapes.push(component_shape(m, c, drawn, at));
                    keys.insert(key, shapes.len() - 1);
                    shapes.len() - 1
                }
            };
            Some(ComponentInstance::placed(id, shape, &m.component_placement(c)))
        }
        _ => {
            let (t, g) = (m.run_type(e)?, m.run_geom(e)?);
            if !g.round || t.profile.is_some() || m.is_built_up(e) {
                return None;
            }
            let key = ShapeKey::Tube(t.material.clone(), 0, m.materials.get(&t.material).map(|x| x.color).unwrap_or_default());
            let shape = match keys.get(&key) {
                Some(n) => *n,
                None => {
                    shapes.push(crate::runs::unit_tube().0.into());
                    keys.insert(key, shapes.len() - 1);
                    shapes.len() - 1
                }
            };
            Some(g.tube_place(id, shape)).filter(ComponentInstance::solid)
        }
    }
}

/// The copies of shapes element `id`'s triangles `own` are, to the last bit ([`copies_of`]), each with where it starts among
/// them.
pub(super) fn copies_in(
    m: &Model,
    of: (Id, &Element),
    draw: (Plants, Fineness),
    own: &[Tri],
    (keys, shapes): (&mut HashMap<ShapeKey, usize>, &mut Vec<Shape>),
) -> Vec<(usize, ComponentInstance)> {
    let mut out = Vec::new();
    for (first, copy) in copies_of(m, of, draw, keys, shapes) {
        let len = shapes.get(copy.shape).map_or(0, |shape| shape.len());
        if let (Some(local), Some(made)) = (shapes.get(copy.shape), own.get(first..first + len))
            && placed(local, &copy, made)
        {
            out.push((first, copy));
        }
    }
    out
}

/// Whether `own` is `local` placed by `copy`, to the last bit.
pub(super) fn placed(local: &[[P3; 3]], copy: &ComponentInstance, own: &[Tri]) -> bool {
    !local.is_empty() && local.len() == own.len() && local.iter().zip(own).all(|(l, t)| l.map(|q| copy.place(q)) == t.p)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::{Value, json};

    use super::*;
    use crate::engine::Session;
    use crate::oracle_tests::{Dice, edit};
    use crate::view3d::{AZIMUTH, ELEVATION};

    /// That `a`, a scene brought up to date, is `b`, the whole scene made again: the same triangles, faces, normals, textures'
    /// ways and copies, planes numbered alike (the same triangles share one), and the same picture.
    fn same(a: &Scene, b: &Scene, what: &str) {
        let differ: Vec<(Id, usize, usize)> = {
            let ids: BTreeSet<Id> = a.spans.iter().chain(&b.spans).map(|s| s.id).collect();
            fn own(x: &Scene, id: Id) -> Vec<Tri> {
                x.span(id).and_then(|s| x.tris.get(s.at.clone())).unwrap_or_default().into_owned()
            }
            ids.into_iter().filter(|id| own(a, *id) != own(b, *id)).map(|id| (id, own(a, id).len(), own(b, id).len())).collect()
        };
        if !differ.is_empty() {
            for (id, ..) in &differ {
                let (x, y) = (a.span(*id), b.span(*id));
                eprintln!("{id}: {x:?} {y:?}");
                if let (Some(x), Some(y)) = (x, y) {
                    for (p, q) in
                        a.tris.get(x.at.clone()).unwrap_or_default().iter().zip(b.tris.get(y.at.clone()).unwrap_or_default().iter())
                    {
                        if p != q {
                            eprintln!("  {p:?}\n  {q:?}");
                            break;
                        }
                    }
                }
            }
        }
        assert!(differ.is_empty(), "{what}: the triangles of (element, brought up to date, made whole) {differ:?}");
        assert!(a.tris.iter().eq(b.tris.iter()), "{what}: triangles");
        assert_eq!(a.tris.copied(), b.tris.copied(), "{what}: the triangles held once, as copies");
        assert!(a.faces == b.faces, "{what}: faces");
        assert!(a.smooth == b.smooth, "{what}: smooth normals");
        assert_eq!(a.spans, b.spans, "{what}: spans");
        assert_eq!((&a.masses, &a.levels), (&b.masses, &b.levels), "{what}: masses and levels");
        assert_eq!(a.strokes, b.strokes, "{what}: model lines");
        let (mut there, mut back) = (HashMap::new(), HashMap::new());
        for (k, (p, q)) in a.planes.iter().zip(&b.planes).enumerate() {
            assert_eq!(*there.entry(*p).or_insert(*q), *q, "{what}: triangle {k}'s plane is another's");
            assert_eq!(*back.entry(*q).or_insert(*p), *p, "{what}: triangle {k}'s plane is another's");
        }
        assert_eq!(a.placements.len(), b.placements.len(), "{what}: copies");
        for ((i, c), (j, d)) in a.placements.iter().zip(&b.placements) {
            assert_eq!((i, c.owner, c.at, c.axes), (j, d.owner, d.at, d.axes), "{what}: a copy");
            assert_eq!(a.shapes.get(c.shape), b.shapes.get(d.shape), "{what}: a copy's shape");
        }
        for t in b.tris.iter() {
            let k = t.texture() as usize;
            assert_eq!(a.skins.get(k).is_some_and(Option::is_some), b.skins.get(k).is_some_and(Option::is_some), "{what}: texture {k}");
        }
        let cam = b.fit(AZIMUTH, ELEVATION, 240, 180);
        assert!(a.render(&cam, &[]).png() == b.render(&cam, &[]).png(), "{what}: the picture");
    }

    /// Runs `cmd` and holds the scene brought up to date to the whole one: the scene after.
    fn held(s: &mut Session, scene: Scene, cmd: &str, p: &Value) -> Scene {
        let before = Arc::clone(&s.model);
        if s.execute(cmd, p).is_err() {
            return scene;
        }
        let up = scene.update(&before, &s.model);
        same(&up, &Scene::new(&s.model), &format!("{cmd} {p}"));
        up
    }

    fn of(s: &Session, category: &str) -> Vec<Id> {
        s.model.elements.iter().filter(|(_, e)| e.category() == category).map(|(id, _)| *id).collect()
    }

    #[test]
    fn moving_a_freestanding_table_only_rebuilds_that_table() {
        let mut s = Session::new();
        s.script(
            r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
               floor {}
               component {"family":"Table","type":"1600 x 900","at":[1300,600]}
               component {"family":"Table","type":"1600 x 900","at":[3000,600]}"#,
        )
        .unwrap();
        let table = of(&s, "component")[0];
        let mut scene = Scene::new(&s.model);
        for (cmd, edit) in [
            ("move", json!({"ids":[table],"by":[200,0]})),
            ("rotate", json!({"ids":[table],"angle":30,"about":[1500,600]})),
            ("undo", json!({})),
            ("redo", json!({})),
        ] {
            let before = Arc::clone(&s.model);
            s.execute(cmd, &edit).unwrap();
            assert!(matches!(scene.made_again(&before, &s.model, &|| true), Made::Cancelled));
            let Made::Some(made) = scene.made_again(&before, &s.model, &|| false) else { panic!("whole scene for {cmd}") };
            assert_eq!(made.keys().copied().collect::<Vec<_>>(), [table]);
            scene = scene.update(&before, &s.model);
            same(&scene, &Scene::new(&s.model), cmd);
        }
    }

    #[test]
    fn a_scene_brought_up_to_date_by_an_edit_is_the_scene_made_whole() {
        let mut s = Session::new();
        s.script(
            r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
               door {"at": [2000, 0]}
               window {"at": [8000, 3000]}
               floor {}
               component {"family": "Table", "type": "1600 x 900", "at": [2000, 3000], "angle": 30}
               component {"family": "Table", "type": "1600 x 900", "at": [5000, 3000]}"#,
        )
        .unwrap();
        let mut scene = Scene::new(&s.model);
        let walls = of(&s, "wall");
        let level = of(&s, "level")[0];
        let table = of(&s, "component")[0];
        let edits = [
            ("move", json!({"ids": [walls[1]], "by": [500, 0]})),
            ("move", json!({"ids": [walls[0]], "by": [0, 300], "end": "end"})),
            ("modify", json!({"id": walls[2], "height": 4000})),
            ("modify", json!({"id": level, "elevation": 500})),
            ("paint", json!({"ids": [walls[0]], "face": "exterior", "material": "Timber"})),
            ("shaft", json!({"boundary": [[3000, 3000], [4000, 3000], [4000, 4000], [3000, 4000]]})),
            ("move", json!({"ids": [table], "by": [1000, 500]})),
            ("copy", json!({"ids": [table], "by": [0, 1500]})),
            ("component", json!({"family": "Chair", "at": [6000, 1000]})),
            ("delete", json!({"ids": [of(&s, "door")[0]]})),
            ("wall", json!({"points": [[4000, 0], [4000, 6000]]})),
            ("material", json!({"name": "Timber", "color": [200, 40, 40]})),
            ("delete", json!({"ids": [walls[3]]})),
        ];
        for (cmd, p) in &edits {
            scene = held(&mut s, scene, cmd, p);
        }
        // An undo and a redo: one model of the history for another.
        for step in ["undo", "redo", "undo"] {
            let before = Arc::clone(&s.model);
            s.execute(step, &json!({})).unwrap();
            let up = scene.update(&before, &s.model);
            same(&up, &Scene::new(&s.model), step);
            scene = up;
        }
    }

    #[test]
    fn a_guest_scene_updates_a_project_cut_when_only_the_cutters_level_changes() {
        use crate::face_void_tests::{id_of, run};

        let mut host = Session::new();
        let target = id_of(&run(&mut host, "floor", json!({"boundary": [[0, 0], [4000, 0], [4000, 4000], [0, 4000]], "offset": 300})));
        let level = id_of(&run(&mut host, "level", json!({"name": "Sleeve level", "elevation": 100})));
        run(
            &mut host,
            "family",
            json!({"name": "Sleeve void", "types": {"A": {}}, "options": {"cut_with_voids_when_loaded": true},
                "forms": [{"void": true, "cuts": "host", "profile": [[-250, -250], [250, -250], [250, 250], [-250, 250]],
                    "from": -500, "to": 700}]}),
        );
        let cutter = id_of(&run(&mut host, "component", json!({"family": "Sleeve void", "at": [2000, 2000], "level": level})));
        run(&mut host, "cut_geometry", json!({"target": target, "cutter": cutter}));
        check_indirect_cut(host, level, target, cutter, 4000);
    }

    #[test]
    fn a_guest_scene_updates_a_project_cut_when_a_join_cutter_is_itself_entirely_cut_away() {
        use crate::face_void_tests::{id_of, run};

        let mut host = Session::new();
        let target = id_of(&run(&mut host, "floor", json!({"boundary": [[0, 0], [4000, 0], [4000, 4000], [0, 4000]], "offset": 700})));
        let wall = run(&mut host, "wall", json!({"points": [[0, 2000], [4000, 2000]], "height": 3000}))["ids"][0].as_u64().unwrap();
        let level = id_of(&run(&mut host, "level", json!({"name": "Cutter level", "elevation": 700})));
        let cutter =
            id_of(&run(&mut host, "floor", json!({"level": level, "boundary": [[1000, 1950], [3000, 1950], [3000, 2050], [1000, 2050]]})));
        // The small floor stays inside the wall at either elevation. Its original volume cuts the large
        // floor at only the first elevation, even though its own visible geometry is empty both times.
        run(&mut host, "join_geometry", json!({"first": wall, "second": cutter}));
        run(&mut host, "join_geometry", json!({"first": cutter, "second": target}));
        check_indirect_cut(host, level, target, cutter, 1500);
    }

    fn check_indirect_cut(mut host: Session, level: Id, target: Id, cutter: Id, elevation: i64) {
        use crate::cowork::{Delta, apply, delta, whole};
        use crate::face_void_tests::run;

        // Keep the edit under the threshold at which the whole scene is rebuilt.
        for i in 0..24 {
            let x = 20_000 + i * 5_000;
            run(&mut host, "wall", json!({"points": [[x, 0], [x, 2000]], "height": 3000}));
        }

        let mut guest = apply(&Model::new("Guest"), &whole(&host.model).unwrap()).unwrap();
        let mut scene = Scene::new(&guest);
        assert!(scene.span(cutter).is_none());
        for (command, params) in [("modify", json!({"id": level, "elevation": elevation})), ("undo", json!({}))] {
            let before = Arc::clone(&host.model);
            run(&mut host, command, params);
            let change = delta(&before, &host.model).unwrap();
            let Delta::Elements { put, .. } = &change else { panic!("expected an element delta: {change:?}") };
            assert!(put.iter().all(|p| p.id != target && p.id != cutter));
            let next = apply(&guest, &change).unwrap();
            let fresh = Scene::new(&next);
            assert!(!scene.tris.iter().eq(fresh.tris.iter()), "{command} must change the cut");
            let Made::Some(made) = scene.made_again(&guest, &next, &|| false) else { panic!("the whole scene was made again") };
            assert!(made.contains_key(&target), "{command} must rebuild the cut target");
            scene = scene.update(&guest, &next);
            same(&scene, &fresh, command);
            guest = next;
        }
    }

    /// A window rising past its wall's top (issue #215) notches the wall: each edit of the window, of the wall's height or of
    /// what its top follows brings the notch up to date, as the scene made whole has it.
    #[test]
    fn a_window_past_its_walls_top_keeps_its_notch_up_to_date_through_edits() {
        let mut s = Session::new();
        s.script(
            r#"type {"category": "window", "name": "Tall", "width": 1200, "height": 1100, "sill": 30}
               wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true, "height": 1060}
               window {"wall": 100002, "offset": 4000, "type": "Tall"}
               roof {"boundary": [[-600, -600], [8600, -600], [8600, 6600], [-600, 6600]], "gable": true}"#,
        )
        .unwrap();
        let mut scene = Scene::new(&s.model);
        let (walls, window, roof) = (of(&s, "wall"), of(&s, "window")[0], of(&s, "roof")[0]);
        let edits = [
            ("modify", json!({"id": walls[0], "height": 900})),
            ("modify", json!({"id": window, "sill": 500})),
            ("modify", json!({"id": walls[0], "height": 2000})),
            ("modify", json!({"id": walls[0], "height": 1060})),
            ("move", json!({"ids": [window], "by": [1500, 0]})),
            ("modify", json!({"ids": walls, "attach_top": roof})),
            ("modify", json!({"ids": walls, "attach_top": null})),
            ("copy", json!({"ids": [walls[0]], "by": [0, -3000]})),
            ("delete", json!({"ids": [window]})),
        ];
        let steps = s.history().len();
        for (cmd, p) in &edits {
            scene = held(&mut s, scene, cmd, p);
        }
        assert_eq!(s.history().len(), steps + edits.len(), "every edit is made: {:?}", &s.history()[steps..]);
        assert!(s.model.elements.values().filter(|e| matches!(e, crate::model::Element::Window(_))).count() == 1, "the copy's");
    }

    /// Framed walls' members are their walls' triangles: an edit of a window in one, of a wall it meets, of the roof its top
    /// is attached to or of the framing type (the library alone) brings them up to date, as the scene made whole has them.
    #[test]
    fn a_framed_walls_members_follow_its_window_its_neighbours_its_roof_and_its_framing_type() {
        let mut s = Session::new();
        s.script(
            r#"type {"category": "wall", "name": "2x4", "layers": [{"function": "finish", "material": "Plaster", "thickness": 13}, {"function": "structure", "material": "Timber", "thickness": 89}]}
               wall {"points": [[0,0],[6000,0],[6000,4000],[0,4000]], "closed": true, "type": "2x4", "height": 2448}
               window {"wall": 100002, "offset": 2000}
               door {"wall": 100003, "offset": 2000}
               roof {"boundary": [[-600, -600], [6600, -600], [6600, 4600], [-600, 4600]], "level": "Level 1", "offset": 2448, "slope": 20}"#,
        )
        .unwrap();
        let walls = of(&s, "wall");
        s.execute("frame", &json!({"ids": walls})).unwrap();
        let mut scene = Scene::new(&s.model);
        let (window, roof) = (of(&s, "window")[0], of(&s, "roof")[0]);
        let edits = [
            ("move", json!({"ids": [window], "by": [700, 0]})),
            ("modify", json!({"id": window, "sill": 400})),
            ("type", json!({"category": "framing", "name": "2x4 @ 406", "spacing": 609.6})),
            ("move", json!({"ids": [walls[1]], "by": [400, 0]})),
            ("modify", json!({"ids": walls, "attach_top": roof})),
            ("modify", json!({"id": roof, "slope": 30})),
            ("wall", json!({"points": [[3000, 0], [3000, 4000]], "type": "2x4", "height": 2448})),
            ("unframe", json!({"id": walls[2]})),
            ("graphics", json!({"view": "{3D}", "hide": ["framing"]})),
            ("delete", json!({"ids": [window]})),
        ];
        for (cmd, p) in &edits {
            scene = held(&mut s, scene, cmd, p);
        }
    }

    /// A framed floor's members are its triangles: a beam moved under it or away, a wall raised to bear it, a partition put on
    /// it, an opening cut, the framing type or the floor type edited (the library alone) bring them up to date, as the scene
    /// made whole has them.
    #[test]
    fn a_framed_floors_members_follow_the_beams_and_walls_under_it_the_walls_on_it_its_openings_and_its_types() {
        let mut s = Session::new();
        s.script(
            r#"type {"category": "floor", "name": "2x8", "layers": [{"function": "substrate", "material": "Timber", "thickness": 18}, {"function": "structure", "material": "Timber", "thickness": 184}]}
               type {"category": "wall", "name": "2x4", "layers": [{"function": "structure", "material": "Timber", "thickness": 89}]}
               type {"category": "beam", "name": "3-2x10", "width": 114, "depth": 235}
               beam {"points": [[0, 3000], [7000, 3000]], "type": "3-2x10", "offset": -202}
               beam {"points": [[0, 9000], [7000, 9000]], "type": "3-2x10", "offset": -202}
               wall {"points": [[0, -2000], [7000, -2000]], "type": "2x4", "base_offset": -2000, "height": 1500}
               floor {"boundary": [[0, 0], [7000, 0], [7000, 6000], [0, 6000]], "type": "2x8"}"#,
        )
        .unwrap();
        let floor = of(&s, "floor")[0];
        s.execute("frame", &json!({"id": floor, "angle": 90})).unwrap();
        let mut scene = Scene::new(&s.model);
        let (beams, wall) = (of(&s, "beam"), of(&s, "wall")[0]);
        let edits = [
            ("move", json!({"ids": [beams[0]], "by": [0, 900]})),
            ("move", json!({"ids": [beams[1]], "by": [0, -6000]})),
            ("modify", json!({"id": beams[0], "offset": -400})),
            ("move", json!({"ids": [wall], "by": [0, 3500]})),
            ("modify", json!({"id": wall, "height": 1798})),
            ("wall", json!({"points": [[3500, 200], [3500, 5800]], "type": "2x4", "height": 2448})),
            ("modify", json!({"id": floor, "openings": [[[1000, 1000], [2000, 1000], [2000, 2200], [1000, 2200]]]})),
            ("type", json!({"category": "framing", "name": "2x4 @ 406", "spacing": 609.6, "bridging": 1500})),
            ("type", json!({"category": "framing", "name": "2x4 @ 406", "lap": 300})),
            ("frame", json!({"id": floor, "angle": 0})),
            (
                "type",
                json!({"category": "floor", "name": "2x8", "layers": [{"function": "structure", "material": "Timber", "thickness": 235}]}),
            ),
            ("graphics", json!({"view": "{3D}", "hide": ["floorframing"]})),
            ("graphics", json!({"view": "{3D}", "show": ["floorframing"]})),
            ("delete", json!({"ids": [beams[0]]})),
            ("unframe", json!({"id": floor})),
        ];
        for (cmd, p) in &edits {
            scene = held(&mut s, scene, cmd, p);
        }
    }

    /// A framed roof's members are its triangles: a wall or a beam under it moved, its slope changed, an opening cut, the
    /// framing type or the roof type edited (the library alone) bring them up to date, as the scene made whole has them.
    #[test]
    fn a_framed_roofs_members_follow_the_walls_and_beams_under_it_its_slope_its_openings_and_its_types() {
        let mut s = Session::new();
        s.script(
            r#"type {"category": "roof", "name": "2x10", "layers": [{"function": "substrate", "material": "Timber", "thickness": 11}, {"function": "structure", "material": "Timber", "thickness": 235}]}
               type {"category": "wall", "name": "2x4", "layers": [{"function": "structure", "material": "Timber", "thickness": 89}]}
               type {"category": "beam", "name": "LVL", "width": 89, "depth": 302}
               beam {"points": [[0, 1500], [8000, 1500]], "type": "LVL", "offset": 3266.03}
               wall {"points": [[0, 500], [8000, 500]], "type": "2x4", "height": 1000}
               roof {"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "gables": [1, 3], "slope": 30, "type": "2x10", "level": "Level 1", "offset": 2400, "overhang": 0}"#,
        )
        .unwrap();
        let roof = of(&s, "roof")[0];
        let (beam, wall) = (of(&s, "beam")[0], of(&s, "wall")[0]);
        s.execute("modify", &json!({"id": wall, "attach_top": roof})).unwrap();
        s.execute("frame", &json!({"ids": [roof, wall]})).unwrap();
        let mut scene = Scene::new(&s.model);
        let edits = [
            ("move", json!({"ids": [beam], "by": [0, 900]})),
            ("modify", json!({"id": beam, "offset": 2000})),
            ("move", json!({"ids": [wall], "by": [0, 300]})),
            ("modify", json!({"id": roof, "slope": 35})),
            ("modify", json!({"id": roof, "openings": [[[1000, 1000], [2000, 1000], [2000, 2200], [1000, 2200]]]})),
            ("type", json!({"category": "framing", "name": "2x4 @ 406", "spacing": 609.6, "bridging": 1500, "rim": true})),
            ("type", json!({"category": "framing", "name": "2x4 @ 406", "lap": 300, "stock": [2440, 3050], "ridge": false})),
            (
                "type",
                json!({"category": "roof", "name": "2x10", "layers": [{"function": "structure", "material": "Timber", "thickness": 184}]}),
            ),
            ("graphics", json!({"view": "{3D}", "hide": ["roofframing"]})),
            ("graphics", json!({"view": "{3D}", "show": ["roofframing"]})),
            ("delete", json!({"ids": [beam]})),
            ("unframe", json!({"id": roof})),
        ];
        for (cmd, p) in &edits {
            scene = held(&mut s, scene, cmd, p);
        }
    }

    #[test]
    fn trusses_follow_their_roof_their_type_and_their_level_and_an_edit_elsewhere_leaves_them() {
        let mut s = Session::new();
        s.script(
            r#"wall {"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true, "height": 3000}
               roof {"boundary": [[-500, -500], [8500, -500], [8500, 6500], [-500, 6500]], "gables": [1, 3], "slope": 30, "level": "Level 2"}
               truss {"start": [2000, 0], "end": [2000, 6000], "on_walls": true}
               truss {"start": [5000, 0], "end": [5000, 6000], "on_walls": true, "plies": 2}
               truss {"start": [20000, 0], "end": [20000, 6000]}"#,
        )
        .unwrap();
        let (roof, trusses) = (of(&s, "roof")[0], of(&s, "truss"));
        let mut scene = Scene::new(&s.model);
        for (cmd, p) in [
            ("modify", json!({"id": roof, "slope": 40})),
            ("modify", json!({"id": roof, "offset": -2500})),
            ("modify", json!({"id": roof, "offset": 100})),
            ("wall", json!({"points": [[30000, 0], [32000, 0]]})),
            ("type", json!({"category": "truss", "name": "Fink 2x4", "family": "Howe Truss", "panel": 1000})),
            ("type", json!({"category": "truss", "name": "Fink 2x4", "web": {"width": 38, "depth": 140}})),
            ("move", json!({"ids": [trusses[1]], "by": [900, 0]})),
            ("modify", json!({"id": trusses[2], "height": 2500})),
            ("modify", json!({"id": of(&s, "level")[1], "elevation": 3300})),
            ("delete", json!({"ids": [roof]})),
            ("delete", json!({"ids": [trusses[0]]})),
        ] {
            scene = held(&mut s, scene, cmd, &p);
        }
    }

    #[test]
    fn a_level_moved_brings_anchored_curtain_rows_up_to_date_as_made_whole() {
        let mut s = Session::new();
        s.script(
            r#"level {"elevation": 3500}
               type {"category": "wall", "name": "Facade", "curtain": {"columns": {"segments": [1500]}, "rows": {"segments": [1000]}, "anchor_rows": true}}
               wall {"points": [[0,0],[9000,0]], "type": "Facade", "height": 8000}"#,
        )
        .unwrap();
        let mut scene = Scene::new(&s.model);
        let level = s.model.levels()[1].0;
        scene = held(&mut s, scene, "modify", &json!({"id": level, "elevation": 4200}));
        held(&mut s, scene, "level", &json!({"elevation": 6500}));
    }

    #[test]
    fn a_curtain_wall_s_copies_are_brought_up_to_date_as_made_whole() {
        let mut s = Session::new();
        s.script(
            r#"type {"category": "wall", "name": "Facade", "curtain": {"columns": {"segments": [1500]}, "rows": {"segments": [1000]}}}
               wall {"points": [[0,0],[9000,0]], "type": "Facade"}
               wall {"points": [[0,5000],[6000,9000]], "type": "Facade"}
               component {"family": "Table", "type": "1600 x 900", "at": [2000, 3000]}"#,
        )
        .unwrap();
        let mut scene = Scene::new(&s.model);
        assert!(scene.placements.len() > 50, "{} copies", scene.placements.len());
        let walls = of(&s, "wall");
        let edits = [
            ("move", json!({"ids": [walls[0]], "by": [500, 700]})),
            ("modify", json!({"id": walls[1], "height": 4000})),
            ("move", json!({"ids": [of(&s, "component")[0]], "by": [100, 0]})),
            ("copy", json!({"ids": [walls[1]], "by": [0, 6000]})),
            ("wall", json!({"points": [[0,-3000],[4500,-3000]], "type": "Facade"})),
            ("delete", json!({"ids": [walls[0]]})),
        ];
        for (cmd, p) in &edits {
            scene = held(&mut s, scene, cmd, p);
        }
        for step in ["undo", "redo", "undo"] {
            let before = Arc::clone(&s.model);
            s.execute(step, &json!({})).unwrap();
            let up = scene.update(&before, &s.model);
            same(&up, &Scene::new(&s.model), step);
            scene = up;
        }
    }

    #[test]
    fn random_edits_of_a_tower_bring_its_scene_up_to_date_as_made_whole() {
        let model = crate::sample::tower::tower_on(crate::sample::tower::Plate::SMALL, 1).unwrap();
        for seed in [1u64, 2] {
            let mut s = Session::new();
            s.reset(model.clone(), None);
            crate::oracle_tests::frame_some(&mut s);
            let mut scene = Scene::new(&s.model);
            let mut dice = Dice(0x9e37_79b9_7f4a_7c15 ^ seed);
            for _ in 0..25 {
                let (cmd, p) = edit(&mut s, &mut dice);
                scene = held(&mut s, scene, &cmd, &p);
            }
        }
    }

    /// The other kinds and commands (3D dimensions, camera views, shaped floors, roofs with a slope for each edge, a wall's top
    /// offset, bars, plan symbols…) edited at random: the scene brought up to date by each is the one made whole.
    #[test]
    fn random_edits_of_the_other_kinds_bring_the_scene_up_to_date_as_made_whole() {
        let model = crate::sample::tower::tower_on(crate::sample::tower::Plate::SMALL, 1).unwrap();
        for seed in [1u64, 2] {
            let mut s = Session::new();
            s.reset(model.clone(), None);
            let mut scene = Scene::new(&s.model);
            let mut dice = Dice(0x3d3d_7a11_c0de_0188 ^ seed);
            for _ in 0..30 {
                let (cmd, p) = crate::oracle_tests::edit_more(&mut s, &mut dice);
                scene = held(&mut s, scene, &cmd, &p);
            }
        }
    }

    /// The same edits where materials' priorities cut what overlaps: what an edit bares or hides of a neighbour is made again.
    #[test]
    fn random_edits_bring_a_scene_cut_by_priority_up_to_date_as_made_whole() {
        type Edit = fn(&mut Session, &mut Dice) -> (String, Value);
        let model = crate::sample::tower::tower_on(crate::sample::tower::Plate::SMALL, 1).unwrap();
        for (seed, edit) in [(1u64, edit as Edit), (2, crate::oracle_tests::edit_more as Edit)] {
            let mut s = Session::new();
            s.reset(model.clone(), None);
            s.execute("material_priorities", &json!({"on": true})).unwrap();
            let mut scene = Scene::new(&s.model);
            let mut dice = Dice(0x7e57_c0de_9e37_79b9 ^ seed);
            for _ in 0..20 {
                let (cmd, p) = edit(&mut s, &mut dice);
                scene = held(&mut s, scene, &cmd, &p);
            }
        }
    }

    #[test]
    fn editing_one_window_reuses_its_neighbours_but_moving_the_wall_moves_them_all() {
        let mut s = Session::new();
        for (name, width) in [("Narrow", 900), ("Wide", 1400)] {
            s.execute("type", &json!({"category":"window","name":name,"width":width,"height":1500})).unwrap();
        }
        let wall = s.execute("wall", &json!({"points":[[0,0],[32000,0]],"height":3500})).unwrap()["ids"][0].as_u64().unwrap();
        for i in 0..15 {
            s.execute("window", &json!({"wall":wall,"type":"Narrow","offset":1400 + 2000 * i,"sill":800})).unwrap();
        }
        // Keep even the move of the wall below the whole-scene threshold.
        for i in 0..64 {
            s.execute("column", &json!({"at":[i * 1000,18000]})).unwrap();
        }
        let windows = of(&s, "window");
        let id = windows[0];
        let mut scene = Scene::new(&s.model);
        let mut rebuilt = Vec::new();
        for (cmd, edit) in [
            ("modify", json!({"id":id,"offset":1200})),
            ("modify", json!({"id":id,"type":"Wide"})),
            ("undo", json!({})),
            ("redo", json!({})),
            ("move", json!({"ids":[wall],"by":[0,600]})),
        ] {
            let before = Arc::clone(&s.model);
            s.execute(cmd, &edit).unwrap();
            let super::super::Patched::Some(patch) = scene.patch(&before, &s.model, &|| false) else { panic!("whole scene for {edit}") };
            assert!(patch.gone.contains(&id) && patch.gone.contains(&wall), "{edit}");
            rebuilt.push(windows.iter().filter(|w| patch.gone.contains(w)).count());
            scene = scene.update(&before, &s.model);
            same(&scene, &Scene::new(&s.model), cmd);
        }
        assert_eq!(rebuilt, [1, 1, 1, 1, 15]);
    }

    #[test]
    fn an_edit_makes_again_what_it_touched_not_the_model() {
        let model = crate::sample::tower::tower_on(crate::sample::tower::Plate::SMALL, 2).unwrap();
        let mut s = Session::new();
        s.reset(model, None);
        let scene = Scene::new(&s.model);
        let before = Arc::clone(&s.model);
        let wall = of(&s, "wall").into_iter().find(|w| s.execute("move", &json!({"ids": [w], "by": [0, 200]})).is_ok()).unwrap();
        let Made::Some(made) = scene.made_again(&before, &s.model, &|| false) else { panic!("the whole scene made again") };
        let all = s.model.elements.len();
        assert!(made.contains_key(&wall));
        assert!(made.len() * 20 < all, "{} of {all} made again", made.len());
    }
}

/// What an edit costs the 10-storey annotated tower's scene, against making it whole: `cargo test --release -p bimcraft-core
/// update_speed -- --ignored --nocapture`.
#[cfg(test)]
#[test]
#[ignore]
fn update_speed() {
    use serde_json::json;
    use std::time::Instant;
    let model = crate::sample::tower::annotated(crate::sample::tower::Plate::REFERENCE, 10).unwrap();
    let mut s = crate::engine::Session::new();
    s.reset(model, None);
    s.model.lookup();
    let t = Instant::now();
    let mut scene = Scene::new(&s.model);
    eprintln!("whole scene: {:.2} s, {} triangles", t.elapsed().as_secs_f64(), scene.tris.len());
    let of = |s: &crate::engine::Session, c: &str| s.model.elements.iter().find(|(_, e)| e.category() == c).map(|(id, _)| *id);
    let level = s.model.levels().into_iter().nth(5).map(|(id, _)| id);
    let edits = [
        ("move a wall", "move", json!({"ids": [of(&s, "wall")], "by": [0, 100]})),
        ("move a component", "move", json!({"ids": [of(&s, "component")], "by": [300, 0]})),
        ("a level's elevation", "modify", json!({"id": level, "elevation": 20_100})),
    ];
    for (what, cmd, p) in edits {
        let before = std::sync::Arc::clone(&s.model);
        if let Err(e) = s.execute(cmd, &p) {
            eprintln!("{what}: {e}");
            continue;
        }
        s.model.lookup();
        let t = Instant::now();
        let made = match scene.made_again(&before, &s.model, &|| false) {
            Made::Some(m) => m.len(),
            _ => usize::MAX,
        };
        let found = t.elapsed().as_secs_f64();
        let up = scene.update(&before, &s.model);
        let updated = t.elapsed().as_secs_f64();
        let t = Instant::now();
        let mesh = super::gpu::Mesh::new(&up, &crate::graphics::Look::of_3d(&s.model));
        let meshed = t.elapsed().as_secs_f64();
        let t = Instant::now();
        let whole = Scene::new(&s.model);
        eprintln!(
            "{what}: {made} elements made again in {found:.3} s; brought up to date {:.3} s; whole {:.2} s; mesh {meshed:.2} s ({})",
            updated - found,
            t.elapsed().as_secs_f64(),
            mesh.is_ok()
        );
        drop(whole);
        scene = up;
    }
}
