//! A section's work brought up to date after an edit, in place: the solids and points of the elements it reaches made again, as a
//! 3D scene is brought up to date ([`crate::view3d::made_again`]), and every other element's left where it is. What it reaches is
//! found from a grid of the work's boxes ([`Near`]), made for the first edit and kept up to date with it, so an edit costs what
//! it reaches, not the model. [`SectionWork::new`] stays the whole computation it is held to (the twin in
//! [`SectionWork::update_in_place`]).

use std::collections::{BTreeSet, HashMap};

use super::SectionWork;
use crate::model::{Element, Id, Model};
use crate::view3d::{self, Kept, MadeAgain, Reach, Solid};

type P3 = [f64; 3];
/// An element's points, made when they are first asked for.
type Cell = Option<std::sync::OnceLock<Vec<P3>>>;

/// What a section's work holds of one element: its solids, and its points that may be its farthest (none: it has no entry).
#[derive(Default)]
pub(crate) struct Entry {
    solids: Vec<Solid>,
    points: Option<Vec<P3>>,
}

/// An edit a work was brought up to date by: from which of its states, what it made again and each one's box before and after.
#[derive(Clone)]
pub(crate) struct Edit {
    pub(crate) from: u64,
    pub(crate) made: BTreeSet<Id>,
    pub(crate) regions: Vec<[P3; 2]>,
}

/// Where a work's elements are: each one's box in the cells of a coarse grid it is in ([`Reach`]'s), those over too many cells
/// apart; and the elements it holds nothing of that could have something.
#[derive(Default)]
pub(crate) struct Near {
    cells: HashMap<[i64; 3], Vec<Id>>,
    everywhere: BTreeSet<Id>,
    empty: BTreeSet<Id>,
    /// Round every box it was given: as far as they reach, or farther.
    extent: Option<[P3; 2]>,
}

impl Near {
    fn of(work: &SectionWork, m: &Model) -> Near {
        let mut near = Near::default();
        for ((id, _), b) in work.placed.iter().zip(&work.boxes) {
            if let Some(b) = b {
                near.add(*id, b);
            }
        }
        near.empty = m.elements.iter().filter(|(id, e)| view3d::draws(e) && work.box_of(**id).is_none()).map(|(id, _)| *id).collect();
        near
    }

    /// Each cell of box `b`, or none where they are too many.
    fn each(b: &[P3; 2], mut f: impl FnMut([i64; 3])) -> bool {
        let Some([xs, ys, zs]) = Reach::cells(b) else { return false };
        for x in xs {
            for y in ys.clone() {
                for z in zs.clone() {
                    f([x, y, z]);
                }
            }
        }
        true
    }

    fn add(&mut self, id: Id, b: &[P3; 2]) {
        self.extent = Some(match self.extent {
            None => *b,
            Some([lo, hi]) => [std::array::from_fn(|k| lo[k].min(b[0][k])), std::array::from_fn(|k| hi[k].max(b[1][k]))],
        });
        let cells = &mut self.cells;
        if !Self::each(b, |c| cells.entry(c).or_default().push(id)) {
            self.everywhere.insert(id);
        }
    }

    fn remove(&mut self, id: Id, b: &[P3; 2]) {
        let cells = &mut self.cells;
        let listed = Self::each(b, |c| {
            if let Some(ids) = cells.get_mut(&c) {
                ids.retain(|i| *i != id);
                if ids.is_empty() {
                    cells.remove(&c);
                }
            }
        });
        if !listed {
            self.everywhere.remove(&id);
        }
    }
}

/// Whether boxes `a` and `b` touch.
fn meets(a: &[P3; 2], b: &[P3; 2]) -> bool {
    (0..3).all(|k| a[0][k] <= b[1][k] && b[0][k] <= a[1][k])
}

impl SectionWork {
    /// Where `placed` holds element `id`.
    fn at(&self, id: Id) -> Option<usize> {
        self.placed.binary_search_by_key(&id, |(id, _)| *id).ok()
    }

    /// Brought up to date in place from `before`, the model it is of, to `after`, by what changed between them: true. False
    /// where an edit reaches too far to tell, and none when `cancelled`: either way left as it was, the whole work of `after`
    /// to be made in the first case.
    pub fn update_in_place(&mut self, before: &Model, after: &Model, cancelled: &(dyn Fn() -> bool + Sync)) -> Option<bool> {
        if !self.is_of(before) {
            return Some(false);
        }
        if self.near.is_none() {
            self.near = Some(Near::of(self, before));
        }
        match view3d::made_again(&*self, before, after, cancelled) {
            MadeAgain::Some(made) => self.apply(before, after, made),
            MadeAgain::Whole => return Some(false),
            MadeAgain::Cancelled => return None,
        }
        // Its twin, which tests hold it to: the work made of the whole model.
        #[cfg(test)]
        let whole = self.made_for.clone().and_then(|made_for| SectionWork::made_for_cancellable(after, made_for, &|| false));
        #[cfg(test)]
        self.same_as(&whole.unwrap_or_else(|| SectionWork::new(after)), after);
        Some(true)
    }

    /// [`SectionWork::update_in_place`], the whole work made where it can't tell.
    pub fn update(mut self, before: &Model, after: &Model) -> SectionWork {
        match self.update_in_place(before, after, &|| false) {
            Some(true) => self,
            _ => self
                .made_for
                .and_then(|made_for| SectionWork::deferred_for_cancellable(after, made_for, &|| false))
                .unwrap_or_else(|| SectionWork::new_deferred(after)),
        }
    }

    /// `made`'s elements' put in place of theirs, as of `after`, this being of `before`.
    fn apply(&mut self, before: &Model, after: &Model, made: HashMap<Id, Entry>) {
        let mut made: Vec<(Id, Entry)> = made.into_iter().collect();
        made.sort_unstable_by_key(|(id, _)| *id);
        let mut regions: Vec<[P3; 2]> = made.iter().filter_map(|(id, _)| self.box_of(*id).copied()).collect();
        regions.extend(made.iter().filter_map(|(_, e)| e.points.as_ref().and_then(|p| view3d::bounds(p.iter().copied()))));
        self.edit = Some(Edit { from: self.generation, made: made.iter().map(|(id, _)| *id).collect(), regions });
        self.generation = super::next_generation();
        // Where each was, and is.
        if let Some(mut near) = self.near.take() {
            for (id, entry) in &made {
                if let Some(b) = self.box_of(*id) {
                    near.remove(*id, b);
                }
                match entry.points.as_ref().and_then(|p| view3d::bounds(p.iter().copied())) {
                    Some(b) => {
                        near.add(*id, &b);
                        near.empty.remove(id);
                    }
                    None if after.elements.get(*id).is_some_and(view3d::draws) => {
                        near.empty.insert(*id);
                    }
                    None => {
                        near.empty.remove(id);
                    }
                }
            }
            self.near = Some(near);
        }
        self.splice_solids(&mut made);
        self.splice_placed(before, made);
        self.of = super::GeometryKey::of(after);
        self.extent = std::sync::OnceLock::new();
    }

    /// The solids of `made` in place of theirs, and each element's range moved by what came in or went out before it.
    fn splice_solids(&mut self, made: &mut [(Id, Entry)]) {
        let edits: Vec<(Id, std::ops::Range<usize>, Vec<Solid>)> = made
            .iter_mut()
            .map(|(id, e)| (*id, self.solids.of_owner(*id), std::mem::take(&mut e.solids)))
            .filter(|(_, r, new)| !(r.is_empty() && new.is_empty()))
            .collect();
        let resized = edits.iter().any(|(_, r, new)| r.len() != new.len());
        // Where each edit's solids start now; and after each, where it ended and what the edits up to it added (or took).
        let mut moved: Vec<(usize, isize)> = Vec::with_capacity(edits.len());
        let mut news: Vec<(Id, std::ops::Range<usize>)> = Vec::with_capacity(edits.len());
        let mut shift = 0isize;
        for (id, r, new) in &edits {
            let start = r.start.saturating_add_signed(shift);
            news.push((*id, start..start + new.len()));
            shift += new.len() as isize - r.len() as isize;
            moved.push((r.end, shift));
        }
        self.solids.splice(edits.into_iter().map(|(_, r, new)| (r, new)).collect());
        if resized {
            for (id, r) in self.ranges.iter_mut() {
                if news.binary_search_by_key(id, |(i, _)| *i).is_ok() {
                    continue;
                }
                let before = moved.partition_point(|(end, _)| *end <= r.start);
                let by = before.checked_sub(1).and_then(|k| moved.get(k)).map_or(0, |(_, s)| *s);
                *r = r.start.saturating_add_signed(by)..r.end.saturating_add_signed(by);
            }
        }
        for (id, r) in news {
            if r.is_empty() {
                self.ranges.remove(&id);
            } else {
                self.ranges.insert(id, r);
            }
        }
    }

    /// The points and boxes of `made` in place of theirs: in place where each had an entry and has one, else all moved once.
    fn splice_placed(&mut self, before: &Model, made: Vec<(Id, Entry)>) {
        // What was deferred and is made now isn't.
        for (id, _) in &made {
            if let Some(at) = self.at(*id)
                && self.cell(at).is_some()
            {
                match before.elements.get(*id) {
                    Some(Element::Component(_)) => self.deferred_components = self.deferred_components.saturating_sub(1),
                    _ => self.deferred_runs = self.deferred_runs.saturating_sub(1),
                }
            }
        }
        if made.iter().all(|(id, e)| self.at(*id).is_some() == e.points.is_some()) {
            for (id, e) in made {
                let (Some(at), Some(points)) = (self.at(id), e.points) else { continue };
                if let Some(b) = self.boxes.get_mut(at) {
                    *b = view3d::bounds(points.iter().copied());
                }
                if let Some(p) = self.placed.get_mut(at) {
                    p.1 = points;
                }
                if let Some(d) = self.deferred.get_mut(at) {
                    *d = None;
                }
            }
            return;
        }
        let deferring = !self.deferred.is_empty();
        let placed = std::mem::take(&mut self.placed);
        let boxes = std::mem::take(&mut self.boxes);
        let mut deferred = std::mem::take(&mut self.deferred).into_iter();
        let n = placed.len() + made.len();
        let (mut p_out, mut b_out) = (Vec::with_capacity(n), Vec::with_capacity(n));
        let mut d_out = Vec::with_capacity(if deferring { n } else { 0 });
        let mut push = |id: Id, points: Vec<P3>, b: Option<[P3; 2]>, d| {
            p_out.push((id, points));
            b_out.push(b);
            if deferring {
                d_out.push(d);
            }
        };
        let made_one = |push: &mut dyn FnMut(Id, Vec<P3>, Option<[P3; 2]>, Cell), id, e: Entry| {
            if let Some(points) = e.points {
                let b = view3d::bounds(points.iter().copied());
                push(id, points, b, None);
            }
        };
        let mut made = made.into_iter().peekable();
        for ((id, points), b) in placed.into_iter().zip(boxes) {
            let d = if deferring { deferred.next().flatten() } else { None };
            // Those made before it that had no entry.
            while let Some((m, e)) = made.next_if(|(m, _)| *m < id) {
                made_one(&mut push, m, e);
            }
            match made.next_if(|(m, _)| *m == id) {
                Some((_, e)) => made_one(&mut push, id, e),
                None => push(id, points, b, d),
            }
        }
        for (m, e) in made {
            made_one(&mut push, m, e);
        }
        self.placed = p_out;
        self.boxes = b_out;
        self.deferred = d_out;
    }

    /// Panics where this work isn't `whole`'s, the work made of all of `m`: each element's solids, and its box and points where
    /// neither defers them; and where what it keeps of itself to find what an edit reaches isn't what it holds.
    #[cfg(test)]
    fn same_as(&self, whole: &SectionWork, m: &Model) {
        let ids: Vec<Id> = self.placed.iter().map(|(id, _)| *id).collect();
        let theirs: Vec<Id> = whole.placed.iter().map(|(id, _)| *id).collect();
        assert_eq!(ids, theirs, "a section's work brought up to date lists other elements than the whole work");
        assert_eq!(self.boxes.len(), self.placed.len(), "a box for each element");
        assert!(self.deferred.is_empty() || self.deferred.len() == self.placed.len(), "a cell for each element, or none");
        let owners: Vec<Id> = self.solids.iter().map(Solid::owner).collect();
        assert!(owners.is_sorted(), "a section's work holds its solids in the order of the elements");
        let mut ranges: HashMap<Id, std::ops::Range<usize>> = HashMap::new();
        for (i, o) in owners.iter().enumerate() {
            ranges.entry(*o).and_modify(|r| r.end = i + 1).or_insert(i..i + 1);
        }
        assert!(ranges == self.ranges, "a section's work brought up to date has each element's solids where it says");
        let deferred = |component: bool| {
            let of = |id: &Id| matches!(m.elements.get(*id), Some(Element::Component(_))) == component;
            self.placed.iter().enumerate().filter(|(at, (id, _))| self.cell(*at).is_some() && of(id)).count()
        };
        assert_eq!((self.deferred_components, self.deferred_runs), (deferred(true), deferred(false)), "what it defers, counted");
        for &id in m.elements.keys() {
            // Made when it shows, as the whole work would make it.
            if self.at(id).is_some_and(|at| self.cell(at).is_some()) {
                continue;
            }
            let mine: Vec<Solid> = self.ranges.get(&id).map_or_else(Vec::new, |r| self.solids.painted(r.clone()).collect());
            let whole_own: Vec<Solid> = whole.ranges.get(&id).map_or_else(Vec::new, |r| whole.solids.painted(r.clone()).collect());
            assert!(
                mine == whole_own,
                "element {id}'s solids ({}, {} of them, {} in the whole work) in a section's work brought up to date aren't the whole \
                 work's",
                m.elements.get(id).map_or("gone", Element::category),
                mine.len(),
                whole_own.len()
            );
        }
        for (at, (id, points)) in self.placed.iter().enumerate() {
            if self.cell(at).is_none() {
                assert_eq!(Some(points), whole.placed.get(at).map(|(_, p)| p), "element {id}'s points");
                assert_eq!(self.boxes.get(at), whole.boxes.get(at), "element {id}'s box");
            }
        }
        if let Some(near) = &self.near {
            let fresh = Near::of(self, m);
            let sorted = |c: &HashMap<[i64; 3], Vec<Id>>| {
                let mut v: Vec<([i64; 3], BTreeSet<Id>)> = c.iter().map(|(k, ids)| (*k, ids.iter().copied().collect())).collect();
                v.sort();
                v
            };
            assert!(sorted(&near.cells) == sorted(&fresh.cells) && near.everywhere == fresh.everywhere, "the grid of a work's boxes");
            assert!(near.empty == fresh.empty, "what a work holds nothing of");
        }
    }
}

impl SectionWork {
    /// The elements whose boxes come within `grow` of what lies before or behind one of `regions` along `back`: all a
    /// picture looking along it may show where they are on its screen, and maybe more. None where the work doesn't keep where
    /// its elements are.
    pub(crate) fn along(&self, regions: &[[P3; 2]], back: P3, grow: f64) -> Option<BTreeSet<Id>> {
        // A view's fresh work keeps no grid of where its elements are; its boxes' union is
        // the extent the prisms grow to, and touching scans the placed elements without one.
        // Candidates more than needed are safe: the scene is made again where they may show.
        let e = match &self.near {
            Some(near) => near.extent?,
            None => {
                let mut e: Option<[P3; 2]> = None;
                for [lo, hi] in self.boxes.iter().flatten() {
                    e = Some(match e {
                        None => [*lo, *hi],
                        Some([a, b]) => {
                            [[a[0].min(lo[0]), a[1].min(lo[1]), a[2].min(lo[2])], [b[0].max(hi[0]), b[1].max(hi[1]), b[2].max(hi[2])]]
                        }
                    });
                }
                e?
            }
        };
        let prisms: Vec<[P3; 2]> = regions
            .iter()
            .map(|[lo, hi]| {
                let (mut lo, mut hi) = (*lo, *hi);
                for k in 0..3 {
                    if back[k].abs() > 1e-12 {
                        (lo[k], hi[k]) = (lo[k].min(e[0][k]), hi[k].max(e[1][k]));
                    }
                    (lo[k], hi[k]) = (lo[k] - grow, hi[k] + grow);
                }
                [lo, hi]
            })
            .collect();
        Some(self.touching(&prisms))
    }
}

impl Kept for SectionWork {
    type Of = Entry;

    fn bounds(&self, id: Id) -> Option<[P3; 2]> {
        self.box_of(id).copied()
    }

    fn touching(&self, boxes: &[[P3; 2]]) -> BTreeSet<Id> {
        let touches = |id: Id| self.box_of(id).is_some_and(|b| boxes.iter().any(|g| meets(b, g)));
        let Some(near) = &self.near else {
            return self.placed.iter().map(|(id, _)| *id).filter(|id| touches(*id)).collect();
        };
        let mut asked: BTreeSet<Id> = BTreeSet::new();
        let mut ask = |id: Id| {
            asked.insert(id);
        };
        for g in boxes {
            let listed = Near::each(g, |c| near.cells.get(&c).into_iter().flatten().for_each(|id| ask(*id)));
            // Too big to ask by cells: every element.
            if !listed {
                self.placed.iter().for_each(|(id, _)| ask(*id));
            }
        }
        near.everywhere.iter().for_each(|id| ask(*id));
        asked.into_iter().filter(|id| touches(*id)).collect()
    }

    fn empty(&self, after: &Model) -> Vec<Id> {
        match &self.near {
            Some(near) => near.empty.iter().copied().collect(),
            None => after.elements.iter().filter(|(id, e)| view3d::draws(e) && self.box_of(**id).is_none()).map(|(id, _)| *id).collect(),
        }
    }

    fn make(&self, m: &Model, elements: &[(Id, &Element)], index: &crate::walls::Index) -> HashMap<Id, Entry> {
        // A view's work makes its elements again as it made them: what it leaves out has no geometry and cuts none of the
        // others, and its shafts and floors are as its phase has them.
        let Some(made_for) = &self.made_for else {
            let made = view3d::element_solids(m, elements, index);
            return made.into_iter().map(|(id, (solids, points))| (id, Entry { solids, points })).collect();
        };
        let omitting = (!made_for.omitted.is_empty()).then(|| crate::walls::Index::new_omitting(m, Some(&made_for.omitted)));
        let index = omitting.as_ref().unwrap_or(index);
        let (left_out, shown): (Vec<_>, Vec<_>) = elements.iter().copied().partition(|(id, _)| made_for.omitted.contains(id));
        view3d::element_solids_omitting(m, &shown, index, Some(&made_for.shafts_not_cutting), made_for.phase.as_deref())
            .into_iter()
            .chain(left_out.into_iter().map(|(id, _)| (id, (Vec::new(), None))))
            .map(|(id, (solids, points))| (id, Entry { solids, points }))
            .collect()
    }

    fn differs(&self, id: Id, made: Option<&Entry>) -> bool {
        // What is made when it shows (a component, a round run) is of its own place alone, which nothing near it changes.
        if self.at(id).is_some_and(|at| self.cell(at).is_some()) {
            return made.is_none_or(|e| e.points.is_none());
        }
        let none = Entry::default();
        let made = made.unwrap_or(&none);
        let solids = match self.ranges.get(&id) {
            Some(range) => !self.solids.are(range.clone(), &made.solids),
            None => !made.solids.is_empty(),
        };
        let points = match self.at(id) {
            Some(at) => self.placed.get(at).map(|(_, p)| p) != made.points.as_ref(),
            None => made.points.is_some(),
        };
        solids || points
    }

    fn bounds_of(made: &Entry) -> Option<[P3; 2]> {
        match &made.points {
            Some(points) => view3d::bounds(points.iter().copied()),
            None => view3d::bounds(made.solids.iter().flat_map(Solid::corners)),
        }
    }
}

#[cfg(test)]
mod card_tests {
    use super::super::*;
    use crate::engine::Session;
    use serde_json::json;

    /// A section's scene turned to look along the model's x axis, through the card's camera, draws the section's picture; and
    /// the card's box keeps of the turned model what the section's clip keeps of the model.
    #[test]
    fn a_section_s_scene_turned_to_look_along_x_draws_its_picture_and_its_box_keeps_what_its_clip_does() {
        let mut s = Session::new();
        s.script(
            r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
               door {"at": [2000, 0]}
               window {"at": [8000, 3000]}
               floor {}
               component {"family":"Desk","type":"1400 x 700","at":[4000,3000],"offset":300}"#,
        )
        .unwrap();
        let section =
            s.execute("section", &json!({"start": [-1000, 2500], "end": [9000, 3500], "depth": 4000})).unwrap()["id"].as_u64().unwrap();
        let elevation = s.execute("elevation", &json!({"facing": "south"})).unwrap()["id"].as_u64().unwrap();
        let m = &s.model;
        let work = SectionWork::new(m);
        let mut checked = 0;
        for id in [section, elevation] {
            let fit = section_fit(m, id, 480, 320);
            for view in [fit, View { scale: fit.scale * 2.5, cx: fit.cx + 900.0, ..fit }] {
                let SceneKept { scene, cam, clip, look, .. } =
                    section_scene_kept(m, &work, (id, view, view), None, None, &|| false).unwrap();
                let picture = scene.picture_cancellable(&cam, Some(&clip), &[], &look, &|| false);
                let (turned_cam, (lo, hi)) = view3d::card_view(&cam, &clip, cam.target);
                let points: Vec<view3d::P3> = scene.tris_list().iter().flat_map(|t| t.p).collect();
                let turned = scene.turned(cam.target, -cam.azimuth);
                let again = turned.picture_cancellable(&turned_cam, Some(&clip), &[], &look, &|| false);
                let differ = picture.rgba.chunks(4).zip(again.rgba.chunks(4)).filter(|(a, b)| a != b).count();
                assert!(differ * 2000 <= picture.rgba.len() / 4, "{differ} pixels differ in {id}'s picture turned");
                // Every corner of the scene, the clip asked of its pixel and depth, the box of the corner turned.
                for (p, q) in points.iter().zip(turned.tris_list().iter().flat_map(|t| t.p)) {
                    let (x, y, z) = cam.project(*p);
                    let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
                    let edge = near(z, clip.near)
                        || clip.far.is_some_and(|f| near(z, clip.near - f))
                        || [clip.x.0, clip.x.1].iter().any(|v| near(x, *v))
                        || [clip.y.0, clip.y.1].iter().any(|v| near(y, *v));
                    if edge {
                        continue;
                    }
                    let kept = !(z > clip.near
                        || clip.far.is_some_and(|f| z < clip.near - f)
                        || x < clip.x.0
                        || x > clip.x.1
                        || y < clip.y.0
                        || y > clip.y.1);
                    let boxed = (0..3).all(|k| q[k] >= lo[k] && q[k] <= hi[k]);
                    assert_eq!(kept, boxed, "{p:?} at ({x}, {y}, {z}) turned to {q:?}: the box {lo:?}..{hi:?}");
                    let (tx, ty, tz) = turned_cam.project(q);
                    assert!((tx - x).abs() < 1e-6 && (ty - y).abs() < 1e-6 && (tz - z).abs() < 1e-6, "{p:?} is seen elsewhere turned");
                    checked += 1;
                }
            }
        }
        assert!(checked > 1000);
    }
}
