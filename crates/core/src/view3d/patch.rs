//! An edit's patch over a scene: the triangles of the elements it made again, as the scene brought up to date
//! ([`Scene::update`]) holds them, kept apart from the scene before, which is left as it is. A view draws the scene before
//! without what the patch names gone and the patch over it, so an edit costs what it touched and never a copy of every
//! triangle; the scene brought up to date stays the whole computation the patch is held to (`patch_tests.rs`).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, OnceLock};

use super::tris;
use super::{Faces, MadeAgain, PlaneTable, Scene, Span, bounds, corner_normals, made_again, plane_of, rules_of, skins_for};
use crate::model::{Element, Id, Model};

/// What an edit changed of a scene.
pub struct Patch {
    /// The elements made again (`update::made_again`), an element the edit removed among them, and the shafts whose outlines
    /// follow a slab among them: what the scene before holds of them isn't drawn.
    pub gone: BTreeSet<Id>,
    /// Their triangles, in id order, as the scene brought up to date holds them: painted, faced, with their normals, and each
    /// numbered among the scene before's planes, and their model lines. No copies held once, levels, scope boxes, masses or scans: those stay the
    /// scene before's.
    pub scene: Scene,
}

/// What [`Scene::patch`] found.
pub enum Patched {
    Some(Box<Patch>),
    /// The edit reaches too much (the library, the project's settings, a quarter of the elements): the scene is made whole.
    Whole,
    Cancelled,
}

impl Scene {
    /// The patch over this scene, `before`'s, that `after` needs.
    pub fn patch(&self, before: &Model, after: &Model, cancelled: &(dyn Fn() -> bool + Sync)) -> Patched {
        let finer = self.finer_in(before, after);
        if self.finer_ids_changed(before, after, &finer) {
            return Patched::Whole;
        }
        // Numbers past a card's planes and copies would need the whole scene numbered again.
        if self.table.next > u32::MAX as usize / 4 {
            return Patched::Whole;
        }
        // A phase change alters which elements the view omits, and with them joins and hosted openings
        // beyond what the edit touched: the whole scene, as `update_for_view_cancellable` has it.
        let own = self.geometry_view.and_then(|id| crate::graphics::graphics_of(after, id)).cloned().unwrap_or_default();
        let own_before = self.geometry_view.and_then(|id| crate::graphics::graphics_of(before, id)).cloned().unwrap_or_default();
        if crate::graphics::omitted_by_phase(after, &own) != self.omitted_by_phase
            || crate::graphics::shafts_not_cutting(after, &own) != self.shafts_not_cutting
            || (crate::graphics::phase_of(before, &own_before) != crate::graphics::phase_of(after, &own)
                && [before, after].iter().any(|m| {
                    m.elements.values().any(|e| {
                        matches!(e, Element::Floor(f) if !f.compositions.is_empty())
                            || matches!(e, Element::Wall(w) if !w.compositions.is_empty())
                    })
                }))
            || own.plants != self.plants
        {
            return Patched::Whole;
        }
        let made = match made_again(self, before, after, cancelled) {
            MadeAgain::Whole => return Patched::Whole,
            MadeAgain::Cancelled => return Patched::Cancelled,
            MadeAgain::Some(made) => made,
        };
        let gone: BTreeSet<Id> = made.keys().copied().collect();
        let ids: Vec<Id> = gone.iter().copied().collect();
        let rules = rules_of(after, gone.iter().copied());
        let mut skins = self.skins.clone();
        let mut table = PlaneTable::over(&self.table);
        let mut shared = tris::Shared::default();
        let mut tris = tris::Tris::default();
        let mut planes: Vec<u32> = Vec::new();
        let mut smooth: Vec<Option<Arc<[super::P3; 3]>>> = Vec::new();
        let mut faces = Faces::default();
        let mut spans: Vec<Span> = Vec::new();
        let mut made = made;
        for (n, &id) in ids.iter().enumerate() {
            if n % 4096 == 0 && cancelled() {
                return Patched::Cancelled;
            }
            let Some(own) = made.remove(&id) else { continue };
            if own.is_empty() {
                continue;
            }
            skins_for(after, &mut skins, &own);
            let codes = Faces::from_iter(own.iter().map(|t| rules.get(&t.owner).map_or("", |r| r.face(&t.p)))).0;
            faces.extend_codes(&codes);
            smooth.extend(corner_normals(&own).into_iter().map(|n| shared.normals(n)));
            planes.extend(own.iter().zip(&codes).map(|(t, f)| plane_of(t, table.assign_over_as(&self.table, t, *f))));
            let box_ = bounds(own.iter().flat_map(|t| t.p)).unwrap_or_default();
            let start = tris.len();
            tris.extend(own);
            let end = tris.len();
            spans.push(Span { id, at: start..end, bounds: box_ });
        }
        let frames: BTreeMap<Id, [f64; 3]> =
            gone.iter().filter_map(|&id| Some((id, super::pattern_frame(after, after.elements.get(id)?)?))).collect();
        // Model lines and shaft opening contours of what it made again, in element order. A host slab edit also
        // refreshes shaft strokes because their 3D contour elevations follow the host surface.
        // Those shafts are gone from the scene before too, or their outlines as they were would show beside the new ones.
        let mut gone = gone;
        gone.extend(super::shafts_redrawn(before, after, &gone));
        let mut strokes = Vec::new();
        if super::has_strokes(after) {
            for &id in &gone {
                if let Some(e) = after.elements.get(id) {
                    super::strokes_of_element(after, id, e, &mut strokes);
                }
            }
        }
        let strokes = super::strokes_drawn(after, self.plants, strokes);
        let scene = Scene {
            geometry_view: self.geometry_view,
            omitted_by_phase: self.omitted_by_phase.clone(),
            plants: self.plants,
            shafts_not_cutting: self.shafts_not_cutting.clone(),
            tris,
            planes,
            smooth,
            faces: Arc::new(faces),
            shared,
            skins,
            frames,
            edges: OnceLock::new(),
            near: OnceLock::new(),
            masses: BTreeSet::new(),
            grounds: BTreeSet::new(),
            shadows: super::shadow::Kept::default(),
            levels: Vec::new(),
            boxes: Vec::new(),
            scans: Vec::new(),
            strokes,
            placements: Vec::new(),
            shapes: Vec::new(),
            shape_keys: HashMap::new(),
            finer: super::Finer::new(),
            refinable: false,
            spans,
            table,
        };
        Patched::Some(Box::new(Patch { gone, scene }))
    }
}
