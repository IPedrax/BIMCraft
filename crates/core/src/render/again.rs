//! A plan drawn again after an edit from its draw before: the elements the edit changed, those whose boxes come near what it
//! changed, and what points at them drawn again, each primitive put in its place among those kept by the pass it was drawn in
//! and the element that pass drew ([`Drawing::stage`]). The rest of the plan is kept as it was drawn.
//!
//! What it draws is what drawing the whole plan again draws, primitive for primitive: tests hold every plan drawn again to the
//! whole draw (the twin in [`draw_kept`]). Where it can't know what an edit reaches (the plan's view, a level or a link changed, a
//! kind of element of no box changed where the plan doesn't draw it, a filled region over the model's ink, a property line clear of
//! the rooms' labels), the whole plan is drawn again.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;

use super::*;

/// How far round what an edit changed elements are drawn again, mm: what joins it or touches it, with room to spare.
const AROUND: f64 = 100.0;
/// The most elements an edit may change before the whole plan is drawn again: past them, drawing again costs as much.
const MOST: usize = 2000;
/// How many times what an edit changed may be found to reach farther than first thought before the whole plan is drawn again.
const TRIES: usize = 3;

/// How a plan is drawn: what a kept draw must match to be drawn again from.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct How {
    pub(crate) key: Guid,
    pub(crate) view: View,
    pub(crate) up: bool,
    pub(crate) k: f32,
    pub(crate) n: f64,
    pub(crate) titled: bool,
    pub(crate) near: Option<[f64; 4]>,
}

/// A plan's draw kept with the model it was drawn of: what the next draw of the same view draws again from
/// ([`super::draw_near_kept`]).
pub struct PlanKept {
    model: Arc<Model>,
    how: How,
    raw: Raw,
    /// Each element the plan looked at that has a box in plan, mm: its own ([`plan_box`]) grown to what it drew.
    boxes: BTreeMap<Id, [f64; 4]>,
    #[cfg(test)]
    pub(crate) again: bool,
}

/// Plan `how` of `m`, and what is kept of it: drawn again from `kept` where that is a draw of the same plan, else whole.
pub(crate) fn draw_kept(m: &Arc<Model>, how: How, kept: Option<PlanKept>) -> (Drawing, PlanKept) {
    let found = kept.filter(|k| k.how == how && !k.raw.whole).and_then(|k| again(m, k));
    #[cfg(test)]
    let again = found.is_some();
    let (raw, boxes) = match found {
        Some(found) => found,
        None => {
            let raw = plan_raw(m, how.key, how.view, how.up, how.k, how.n, true, how.near, None);
            let boxes = boxes_of(m, &raw, None);
            (raw, boxes)
        }
    };
    let d = plan_finish(m, how.key, how.up, how.titled, raw.d.copy(), &raw.underlay);
    // Its twin, which tests hold it to: the whole plan drawn again.
    #[cfg(test)]
    if again {
        let whole = plan_raw(m, how.key, how.view, how.up, how.k, how.n, true, how.near, None);
        for ((a, x), (b, y)) in raw.outlines.iter().zip(&whole.outlines) {
            assert!(a == b && x == y, "a plan drawn again has another outline of {a} ({b}): {x:?} / {y:?}");
        }
        assert_eq!(raw.outlines.len(), whole.outlines.len(), "a plan drawn again has other outlines");
        assert!(raw.edges == whole.edges, "a plan drawn again has other inked edges");
        let whole_boxes = boxes_of(m, &whole, None);
        assert_eq!(raw.elements, whole.elements, "a plan drawn again looks at other elements than the whole plan drawn again");
        assert_eq!(raw.underlay, whole.underlay, "a plan drawn again has another underlay");
        assert_eq!(boxes, whole_boxes, "a plan drawn again keeps other boxes than the whole plan's");
        let whole = plan_finish(m, how.key, how.up, how.titled, whole.d, &whole.underlay);
        if let Some(i) = first_difference(&d, &whole) {
            let say = |d: &Drawing, raw: &Drawing| {
                let kind = |p: Option<&Prim>| match p {
                    Some(Prim::Line { pts, width, color, dash, .. }) => {
                        format!("line {} pts w {width} {color:?} dash {dash:?} {:?}", pts.len(), pts.first())
                    }
                    Some(Prim::Fill { rings, color }) => {
                        format!("fill {} rings {color:?} {:?}", rings.len(), rings.first().and_then(|r| r.first()))
                    }
                    Some(Prim::Text { .. }) => "text".into(),
                    Some(Prim::Image { .. }) => "image".into(),
                    None => "none".into(),
                };
                format!(
                    "{} owner {:?} part {:?} pen {:?} sub {:?}; raw stage {:?} drawer {:?}",
                    kind(d.prims.get(i)),
                    d.owners.get(i),
                    d.parts.get(i),
                    d.pens.get(i),
                    d.subs.get(i),
                    raw.stages.get(i),
                    raw.drawers.get(i)
                )
            };
            let whole_raw = plan_raw(m, how.key, how.view, how.up, how.k, how.n, true, how.near, None);
            let mut wr = whole_raw.d;
            wr.mark();
            for j in i.saturating_sub(6)..i + 6 {
                let k = |d: &Drawing| match d.prims.get(j) {
                    Some(Prim::Line { pts, .. }) => format!("L{} {:?}", pts.len(), pts.first()),
                    Some(Prim::Fill { rings, .. }) => format!("F{}", rings.len()),
                    _ => "?".into(),
                };
                eprintln!(
                    "{j}: again {:?} {:?} {} | whole {:?} {:?} {}",
                    raw.d.stages.get(j),
                    raw.d.drawers.get(j),
                    k(&raw.d),
                    wr.stages.get(j),
                    wr.drawers.get(j),
                    k(&wr)
                );
            }
            panic!(
                "a plan drawn again isn't the whole plan drawn again: primitive {i} of {} (whole {})\n again: {}\n whole: {}",
                d.prims.len(),
                whole.prims.len(),
                say(&d, &raw.d),
                say(&whole, &wr),
            );
        }
    }
    let kept = PlanKept {
        model: Arc::clone(m),
        how,
        raw,
        boxes,
        #[cfg(test)]
        again,
    };
    (d, kept)
}

/// The kinds of element a plan never reads to draw another: what an edit to one changes is its own drawing, and what points at it.
fn inert(e: &Element) -> bool {
    matches!(
        e,
        Element::Dimension(_)
            | Element::Dimension3D(_)
            | Element::Tag(_)
            | Element::Text(_)
            | Element::Spot(_)
            | Element::DetailLine(_)
            | Element::FilledRegion(_)
            | Element::DetailGroup(_)
            | Element::RepeatingDetail(_)
            | Element::ModelGroup(_)
            | Element::Section(_)
            | Element::Elevation(_)
            | Element::Sheet(_)
            | Element::Viewport(_)
            | Element::Schedule(_)
            | Element::View3D(_)
            | Element::DetailView(_)
            | Element::PlanView(_)
            | Element::Circuit(_)
            | Element::Part(_)
            | Element::PanelSchedule(_)
            | Element::RebarDetail(_)
            | Element::ColumnSchedule(_)
            | Element::GraphicLegend(_)
            | Element::ProjectInfo(_)
            | Element::Grid(_)
            | Element::RefPlane(_)
            | Element::Room(_)
            | Element::PointCloud(_)
            | Element::CadImport(_)
            | Element::Image(_)
    )
}

/// The kinds a plan draws under or in front of all the rest, of no pass of their own elements.
fn under(e: &Element) -> bool {
    matches!(e, Element::PointCloud(_) | Element::CadImport(_) | Element::Image(_))
}

/// The kinds of which a plan draws all or none again: one's drawing reads every other's (a reference plane's name moves out of
/// another's way, a bar seen where another was is drawn once, a region keeps no ink under a masking one drawn before it).
fn together(e: &Element) -> bool {
    matches!(e, Element::RefPlane(_) | Element::Rebar(_) | Element::FilledRegion(_))
}

fn meets(a: &[f64; 4], b: &[f64; 4], by: f64) -> bool {
    a[0] - by <= b[2] && b[0] <= a[2] + by && a[1] - by <= b[3] && b[1] <= a[3] + by
}

fn union(a: Option<[f64; 4]>, b: Option<[f64; 4]>) -> Option<[f64; 4]> {
    match (a, b) {
        (Some(a), Some(b)) => Some([a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]),
        (a, b) => a.or(b),
    }
}

/// Whether an element is among a set, asked of each primitive in order: a pass's primitives come element by element, so the set
/// is asked once a run of them.
struct Among<'a> {
    set: Option<&'a HashSet<Id>>,
    last: Option<(Id, bool)>,
}

impl<'a> Among<'a> {
    /// Among `set`; none, every element.
    fn new(set: Option<&'a HashSet<Id>>) -> Among<'a> {
        Among { set, last: None }
    }

    fn holds(&mut self, id: Id) -> bool {
        let Some(set) = self.set else { return true };
        match self.last {
            Some((last, holds)) if last == id => holds,
            _ => {
                let holds = set.contains(&id);
                self.last = Some((id, holds));
                holds
            }
        }
    }
}

/// What each element drew in `d`, by the passes that drew for it: the box of its primitives, mm.
fn drawn_boxes(d: &Drawing, only: Option<&HashSet<Id>>) -> BTreeMap<Id, [f64; 4]> {
    let mut px: BTreeMap<Id, [f32; 4]> = BTreeMap::new();
    let mut among = Among::new(only);
    for (prim, drawer) in d.prims.iter().zip(&d.drawers) {
        let Some(id) = drawer else { continue };
        if !among.holds(*id) {
            continue;
        }
        let b = pick::bounds(prim);
        if !(b[0] <= b[2] && b[1] <= b[3]) || !b.iter().all(|v| v.is_finite()) {
            continue;
        }
        let e = px.entry(*id).or_insert(b);
        *e = [e[0].min(b[0]), e[1].min(b[1]), e[2].max(b[2]), e[3].max(b[3])];
    }
    px.into_iter()
        .filter_map(|(id, b)| {
            let corners = [(b[0], b[1]), (b[2], b[1]), (b[0], b[3]), (b[2], b[3])].map(|q| d.view.mm(q));
            let lo = corners.iter().fold(P2(f64::INFINITY, f64::INFINITY), |a, p| P2(a.0.min(p.0), a.1.min(p.1)));
            let hi = corners.iter().fold(P2(f64::NEG_INFINITY, f64::NEG_INFINITY), |a, p| P2(a.0.max(p.0), a.1.max(p.1)));
            let b = [lo.0, lo.1, hi.0, hi.1];
            b.iter().all(|v| v.is_finite()).then_some((id, b))
        })
        .collect()
}

/// The boxes of the elements `raw` looked at: each one's own grown to what it drew; of those in `only`, else all.
fn boxes_of(m: &Model, raw: &Raw, only: Option<&HashSet<Id>>) -> BTreeMap<Id, [f64; 4]> {
    use rayon::prelude::*;
    let drawn = drawn_boxes(&raw.d, only);
    let ids: Vec<Id> = raw.elements.iter().copied().filter(|id| only.is_none_or(|o| o.contains(id))).collect();
    ids.into_par_iter()
        .filter_map(|id| {
            let own = m.elements.get(id).filter(|e| !matches!(e, Element::Component(_))).and_then(|e| plan_box(m, id, e));
            union(own, drawn.get(&id).copied()).map(|b| (id, b))
        })
        .collect()
}

/// `kept` drawn again for `m`, with the boxes of what it looks at; none where it must be drawn whole.
fn again(m: &Arc<Model>, kept: PlanKept) -> Option<(Raw, BTreeMap<Id, [f64; 4]>)> {
    let PlanKept { model: before, how, raw: mut old, mut boxes, .. } = kept;
    let changed: BTreeSet<Id> = match m.changed_since(&before) {
        // With the pipes that follow ground the edit touched, which moved with it.
        crate::ids::Changed::Ids(ids) => ids.iter().copied().chain(crate::irrigation::follow::followers(m, &ids)).collect(),
        crate::ids::Changed::All => return None,
    };
    if changed.is_empty() {
        return Some((old, boxes));
    }
    // Numbered by sheet, a cloud anywhere on this view's sheet, or the view put on another, may change what its tags say.
    if m.revisions_by_sheet && m.revision_numbers_on(how.key) != before.revision_numbers_on(how.key) {
        return None;
    }
    if changed.len() > MOST {
        return None;
    }
    let level = m.plan_level(how.key).map_or(how.key, |l| m.guid(l));
    let parent = match m.elements.get(how.key) {
        Some(Element::PlanView(crate::model::PlanView { parent: Some(p), .. })) => Some(*p),
        _ => None,
    };
    // Where the edit is: each changed element's box before and after; a room's point, which may now be in another's region.
    let mut reach: Vec<[f64; 4]> = Vec::new();
    let mut again_under = false;
    let points = |p: P2| [p.0, p.1, p.0, p.1];
    for &id in &changed {
        let (was, is) = (before.elements.get(id), m.elements.get(id));
        for (model, e) in [(&*before, was), (&**m, is)] {
            let Some(e) = e else { continue };
            let g = model.guid(id);
            // What the whole plan reads: its view, its parent's, a level, a linked model.
            if matches!(e, Element::Level(_) | Element::Link(_)) || g == how.key || Some(g) == parent || g == level {
                return None;
            }
            again_under |= under(e);
            if let Element::Room(r) = e {
                reach.push(points(r.point));
            }
        }
        let own = union(was.and_then(|e| plan_box(&before, id, e)), is.and_then(|e| plan_box(m, id, e)));
        let b = union(own, boxes.get(&id).copied());
        match b {
            Some(b) => reach.push(b),
            // Of no box and drawn nowhere in the plan: only a kind no other's drawing reads.
            None if was.into_iter().chain(is).all(inert) => {}
            None => return None,
        }
    }
    let range = plan_range_of(m, how.key, level, how.up);
    let components = super::plan_components(m, level, &range, how.up, how.near, true);
    let old_elements: BTreeSet<Id> = old.elements.iter().copied().collect();
    let lookups = [m.lookup(), before.lookup()];
    let changed_set: HashSet<Id> = changed.iter().copied().collect();
    let mut only = to_draw([m, &before], &old, &boxes, &changed, &reach, &lookups);
    // What is kept of the draw before, taken from as the plan drawn again is put together.
    let mut base = Old::new(std::mem::replace(&mut old.d, Drawing::new(how.view)), HashSet::new(), again_under);
    for _ in 0..TRIES {
        // Which of them the plan shows now: the rest look at what they did.
        let candidates: Vec<(Id, &Element)> = only.iter().filter_map(|id| Some((*id, m.elements.get(*id)?))).collect();
        let near = near_only(m, how.key, candidates, how.near);
        let shown: BTreeSet<Id> = if how.up {
            near.into_iter()
                .filter(|(id, e)| !matches!(e, Element::Component(_)) || components.contains_key(id))
                .map(|(id, _)| id)
                .collect()
        } else {
            plan_filter(m, how.key, level, &range, &components, near.into_iter()).into_iter().map(|(id, _)| id).collect()
        };
        let ids: BTreeSet<Id> = old_elements.iter().copied().filter(|id| !only.contains(id)).chain(shown).collect();
        let elements: Vec<(Id, &Element)> = ids.iter().filter_map(|id| Some((*id, m.elements.get(*id)?))).collect();
        if elements.len() != ids.len() {
            return None;
        }
        let coloured = old.coloured.iter().any(|id| !only.contains(id));
        let outlines = old.outlines.iter().filter(|(id, _)| !only.contains(id)).cloned().collect();
        let gaps = old.gaps.iter().filter(|(id, _)| !only.contains(id)).map(|(id, g)| (*id, g.clone())).collect();
        let only_set: HashSet<Id> = only.iter().copied().collect();
        base.only.clone_from(&only_set);
        let redraw = Redraw {
            components: &components,
            elements,
            only: only_set,
            outlines,
            gaps,
            rooms: old.rooms.clone(),
            coloured,
            under: again_under,
            base: Some(&mut base),
        };
        let new = plan_raw(m, how.key, how.view, how.up, how.k, how.n, true, how.near, Some(redraw));
        if new.whole || (coloured || !new.coloured.is_empty()) != !old.coloured.is_empty() {
            return None;
        }
        // What the changed elements draw now may reach past their boxes: drawn again with what is near that too.
        reach.extend(drawn_boxes(&new.d, Some(&changed_set)).into_values());
        let mut more = to_draw([m, &before], &old, &boxes, &changed, &reach, &lookups);
        // A room's colour reaches the sills round it, as it is now.
        let coloured_now: Vec<[f64; 4]> = new.rooms.iter().filter(|(id, _)| new.coloured.contains(id)).filter_map(|(_, b)| *b).collect();
        more.extend(gaps::sills_near(m, &boxes, &coloured_now));
        // An outline next to one drawn again whose inked edges changed too, as a corner carried on along another's changed.
        more.extend(changed_edges(&old.edges, &new.edges, &only));
        if !more.is_subset(&only) {
            // What the regions drawn again took of the draw before is still in it, copied: free to take again.
            base.taken.iter_mut().for_each(|t| *t = false);
            only.extend(more);
            continue;
        }
        let merged = merge(base, old, new)?;
        // The boxes of what was drawn again, the rest as they were.
        boxes.retain(|id, _| !only.contains(id) && ids.contains(id));
        let only_set: HashSet<Id> = only.iter().copied().collect();
        boxes.extend(boxes_of(m, &merged, Some(&only_set)));
        return Some((merged, boxes));
    }
    None
}

/// The elements not in `only` whose inked edges in `new` aren't those in `old`.
fn changed_edges(old: &[(Id, Vec<Vec<P2>>)], new: &[(Id, Vec<Vec<P2>>)], only: &BTreeSet<Id>) -> BTreeSet<Id> {
    fn by(runs: &[(Id, Vec<Vec<P2>>)]) -> BTreeMap<Id, Vec<&Vec<Vec<P2>>>> {
        let mut out: BTreeMap<Id, Vec<&Vec<Vec<P2>>>> = BTreeMap::new();
        for (id, r) in runs {
            out.entry(*id).or_default().push(r);
        }
        out
    }
    let (was, now) = (by(old), by(new));
    now.into_iter().filter(|(id, r)| !only.contains(id) && was.get(id) != Some(r)).map(|(id, _)| id).collect()
}

/// The elements to draw again after an edit that changed `changed`, whose boxes are `reach`: those, those near, the rooms whose
/// regions are near or that have none, and what points at any of them; of a kind drawn together, all.
fn to_draw(
    [m, before]: [&Model; 2],
    old: &Raw,
    boxes: &BTreeMap<Id, [f64; 4]>,
    changed: &BTreeSet<Id>,
    reach: &[[f64; 4]],
    lookups: &[Arc<crate::derived::Lookup>; 2],
) -> BTreeSet<Id> {
    let near = |b: &[f64; 4]| reach.iter().any(|r| meets(r, b, AROUND));
    let mut only: BTreeSet<Id> = changed.iter().copied().filter(|id| m.elements.get(*id).is_some()).collect();
    only.extend(boxes.iter().filter(|(_, b)| near(b)).map(|(id, _)| *id));
    only.extend(old.rooms.iter().filter(|(_, b)| b.as_ref().is_none_or(near)).map(|(id, _)| *id));
    // What points at them, and at what points at them, now or before the edit.
    // A room with a tag gives up its own label: one that got, lost or changed a tag is lettered again.
    let room = |m: &Model, id: Id| match m.elements.get(id) {
        Some(Element::Tag(t)) => m.elements.id(t.host).filter(|h| matches!(m.elements.get(*h), Some(Element::Room(_)))),
        _ => None,
    };
    only.extend(changed.iter().flat_map(|&id| [room(m, id), room(before, id)]).flatten().filter(|h| m.elements.get(*h).is_some()));
    let mut todo: Vec<Id> = only.iter().copied().chain(changed.iter().copied()).collect();
    while let Some(id) = todo.pop() {
        let guids = [m.elements.guid(id), before.elements.guid(id)];
        for r in lookups.iter().zip(guids).flat_map(|(lookup, g)| g.into_iter().flat_map(|g| lookup.referrers(&g).collect::<Vec<_>>())) {
            if m.elements.get(r).is_some() && only.insert(r) {
                todo.push(r);
            }
        }
    }
    if only.iter().any(|id| m.elements.get(*id).is_some_and(together)) {
        only.extend(old.elements.iter().copied().filter(|id| m.elements.get(*id).is_some_and(together)));
    }
    // A section's mark and a callout's print the sheet the view they open is on, and its number there: what a viewport or a sheet
    // changed may say. (A reference section, which points at the section it opens, is among what points at that one.)
    let on_paper = |m: &Model, id: Id| matches!(m.elements.get(id), Some(Element::Viewport(_) | Element::Sheet(_)));
    if changed.iter().any(|&id| on_paper(m, id) || on_paper(before, id)) {
        let opens = |id: &Id| matches!(m.elements.get(*id), Some(Element::Section(_) | Element::DetailView(_)));
        only.extend(old.elements.iter().copied().filter(opens));
    }
    // A reference plane's name keeps off the elevation marks and the components' lines: one changed, the planes are named again.
    let in_the_way = |m: &Model, id: Id| matches!(m.elements.get(id), Some(Element::Component(_) | Element::Elevation(_)));
    if only.iter().chain(changed).any(|&id| in_the_way(m, id) || in_the_way(before, id)) {
        only.extend(old.elements.iter().copied().filter(|id| matches!(m.elements.get(*id), Some(Element::RefPlane(_)))));
    }
    // And as it was.
    let coloured: Vec<[f64; 4]> = old
        .rooms
        .iter()
        .filter(|(id, _)| old.coloured.contains(id) && (only.contains(id) || changed.contains(id)))
        .filter_map(|(_, b)| *b)
        .collect();
    only.extend(gaps::sills_near(m, boxes, &coloured));
    only
}

/// The order of a primitive of pass `stage`, owned by `owner`, drawn for `drawer`: the model's layer first, what links build first
/// in it ([`Drawing::linked_under`]), then by pass and element.
fn order(stage: u16, owner: Option<Id>, drawer: Option<Id>) -> (bool, bool, u16, Option<Id>) {
    if stage < stage::REGION { (false, !owner.is_some_and(crate::link::is_linked), stage, drawer) } else { (true, false, stage, drawer) }
}

/// Whether pass `stage` is drawn for no one element, all again whenever the plan is.
fn whole_pass(stage: u16) -> bool {
    matches!(stage, stage::UNION | stage::ORIGIN)
}

/// A draw before, whose primitives are taken from as a plan drawn again is put together ([`splice`]).
pub(crate) struct Old {
    d: Drawing,
    subs: Vec<Option<&'static str>>,
    caps: Vec<crate::lines::LineCap>,
    /// Those taken already.
    taken: Vec<bool>,
    /// The elements drawn again, whose primitives aren't kept.
    only: HashSet<Id>,
    /// Whether the scans, pictures and CAD drawings are drawn again.
    under: bool,
}

impl Old {
    fn new(mut d: Drawing, only: HashSet<Id>, under: bool) -> Old {
        d.mark();
        let subs = d.take_subs();
        let caps = d.take_caps();
        let taken = vec![false; d.prims.len()];
        Old { d, subs, caps, taken, only, under }
    }

    /// Whether its primitive `i` is kept, `again` saying whether an element is drawn again; none where it is of no pass, or of
    /// a pass of one element each and of none.
    fn keeps(&self, i: usize, again: &mut Among) -> Option<bool> {
        let (stage, drawer) = (*self.d.stages.get(i)?, *self.d.drawers.get(i)?);
        Some(match stage {
            s if whole_pass(s) => false,
            stage::BEHIND | stage::FRONT => !self.under,
            0 => return None,
            _ => !again.holds(drawer?),
        })
    }
}

/// The primitives of `old` and `new` of passes before `upto`, each in its place: `old`'s but those of the elements drawn again and
/// of the passes drawn whole again, and all `new`'s; `new` holds them after, and its primitives of later passes. None where a
/// primitive isn't of the pass and element it should be. `copy`: `old`'s copied, so a draw that finds it must reach farther can
/// begin again from the whole draw before; else moved.
pub(crate) fn splice(old: &mut Old, new: &mut Drawing, upto: u16, copy: bool) -> Option<()> {
    new.mark();
    let mut kept = Vec::with_capacity(old.d.prims.len());
    let mut again = Among::new(Some(&old.only));
    for i in 0..old.d.prims.len() {
        if !old.taken[i] && *old.d.stages.get(i)? < upto && old.keeps(i, &mut again)? {
            kept.push(i);
        }
    }
    let ours: Vec<usize> = (0..new.prims.len()).filter(|&j| new.stages[j] < upto).collect();
    let later: Vec<usize> = (0..new.prims.len()).filter(|&j| new.stages[j] >= upto).collect();
    // Every primitive drawn again is of a pass: a pass of one element each has its element.
    for &j in &ours {
        let (stage, drawer) = (new.stages[j], new.drawers[j]);
        if stage == 0 || (drawer.is_none() && !whole_pass(stage) && !matches!(stage, stage::BEHIND | stage::FRONT)) {
            return None;
        }
    }
    let key_a = |i: usize| order(old.d.stages[i], old.d.owners[i], old.d.drawers[i]);
    let key_b = |j: usize| order(new.stages[j], new.owners[j], new.drawers[j]);
    // Both in order already: the whole draw's order is the passes' and the elements' in each.
    let sorted = |keys: Vec<(bool, bool, u16, Option<Id>)>| keys.windows(2).all(|w| w[0] <= w[1]);
    if !sorted(kept.iter().map(|&i| key_a(i)).collect()) || !sorted(ours.iter().map(|&j| key_b(j)).collect()) {
        return None;
    }
    let mut picks: Vec<(bool, usize)> = Vec::with_capacity(kept.len() + ours.len());
    let (mut i, mut j) = (0, 0);
    while i < kept.len() || j < ours.len() {
        let from_old = match (kept.get(i), ours.get(j)) {
            (Some(&x), Some(&y)) => key_a(x) <= key_b(y),
            (Some(_), None) => true,
            (None, _) => false,
        };
        if from_old {
            picks.push((true, kept[i]));
            i += 1;
        } else {
            picks.push((false, ours[j]));
            j += 1;
        }
    }
    picks.extend(later.into_iter().map(|j| (false, j)));
    let subs_new = new.take_subs();
    let caps_new = new.take_caps();
    let n = picks.len();
    let mut prims_new: Vec<Option<Prim>> = std::mem::take(&mut new.prims).into_iter().map(Some).collect();
    let (owners_new, parts_new, pens_new) =
        (std::mem::take(&mut new.owners), std::mem::take(&mut new.parts), std::mem::take(&mut new.pens));
    let (stages_new, drawers_new) = (std::mem::take(&mut new.stages), std::mem::take(&mut new.drawers));
    new.prims.reserve(n);
    new.owners.reserve(n);
    new.parts.reserve(n);
    new.pens.reserve(n);
    new.subs.reserve(n);
    new.caps.reserve(n);
    new.stages.reserve(n);
    new.drawers.reserve(n);
    for (from_old, k) in picks {
        if from_old {
            old.taken[k] = true;
            let prim = old.d.prims.get_mut(k)?;
            new.prims.push(if copy {
                prim.clone()
            } else {
                std::mem::replace(prim, Prim::Line { pts: Vec::new(), width: 0.0, color: Rgb(0, 0, 0), dash: None, closed: false })
            });
            new.owners.push(old.d.owners[k]);
            new.parts.push(old.d.parts[k]);
            new.pens.push(old.d.pens[k]);
            new.subs.push(old.subs.get(k).copied().flatten());
            new.caps.push(old.caps.get(k).copied().unwrap_or_default());
            new.stages.push(old.d.stages[k]);
            new.drawers.push(old.d.drawers[k]);
        } else {
            new.prims.push(prims_new.get_mut(k)?.take()?);
            new.owners.push(owners_new[k]);
            new.parts.push(parts_new[k]);
            new.pens.push(pens_new[k]);
            new.subs.push(subs_new.get(k).copied().flatten());
            new.caps.push(caps_new.get(k).copied().unwrap_or_default());
            new.stages.push(stages_new[k]);
            new.drawers.push(drawers_new[k]);
        }
    }
    Some(())
}

/// `old`'s primitives but those drawn again, and `new`'s, each in its place; none where a primitive isn't of the pass and element it
/// should be.
fn merge(mut old: Old, old_raw: Raw, new: Raw) -> Option<Raw> {
    let only = &old.only;
    let Raw { underlay, outlines: _, edges: old_edges, rooms, coloured, .. } = old_raw;
    let Raw {
        d: mut b, underlay: new_underlay, outlines, gaps, edges: new_edges, rooms: new_rooms, coloured: new_coloured, elements, ..
    } = new;
    let mut edges: Vec<(Id, Vec<Vec<P2>>)> = old_edges.into_iter().filter(|(id, _)| !only.contains(id)).collect();
    edges.extend(new_edges.into_iter().filter(|(id, _)| only.contains(id)));
    edges.sort_by_key(|(id, _)| *id);
    let underlay = underlay.into_iter().filter(|id| !only.contains(id)).chain(new_underlay).collect();
    let rooms = rooms.into_iter().filter(|(id, _)| !only.contains(id)).chain(new_rooms).collect();
    let coloured = coloured.into_iter().filter(|id| !only.contains(id)).chain(new_coloured).collect();
    // The shared nested instances: the old drawing's of the hosts not drawn again, and the new one's of those that are.
    let mut nested: Vec<crate::render::NestedPick> = old.d.nested.iter().filter(|n| !only.contains(&n.host)).cloned().collect();
    nested.extend(std::mem::take(&mut b.nested).into_iter().filter(|n| only.contains(&n.host)));
    splice(&mut old, &mut b, u16::MAX, false)?;
    b.nested = nested;
    if !old.under {
        b.pictured = old.d.pictured;
    }
    let model_end = b.stages.iter().filter(|s| **s < stage::REGION).count();
    b.regions = regions::Layers::new(model_end, None);
    b.notes = Vec::new();
    b.stage = 0;
    b.drawer = None;
    Some(Raw { d: b, underlay, elements, outlines, gaps, edges, rooms, coloured, whole: false })
}

/// The first primitive where two drawings differ, in what it is or whose it is; none, the same.
#[cfg(test)]
pub(crate) fn first_difference(a: &Drawing, b: &Drawing) -> Option<usize> {
    let n = a.prims.len().max(b.prims.len());
    (0..n).find(|&i| {
        let (Some(p), Some(q)) = (a.prims.get(i), b.prims.get(i)) else { return true };
        !p.same_as(q)
            || a.owners.get(i) != b.owners.get(i)
            || a.parts.get(i) != b.parts.get(i)
            || a.pens.get(i) != b.pens.get(i)
            || a.subs.get(i).copied().flatten() != b.subs.get(i).copied().flatten()
            || a.cap(i) != b.cap(i)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Session;
    use serde_json::json;

    /// The sample house and a far row of rooms, and a view of each storey's plan: fitted, and zoomed in on a corner.
    fn house() -> (Session, Id) {
        let mut s = Session::new();
        s.script(crate::sample::SAMPLE).unwrap();
        s.script(
            r#"wall {"points": [[60000, 0], [60000, 5000], [84000, 5000], [84000, 0]], "closed": true, "type": "Exterior - 300mm"}
            wall {"points": [[64000, 0], [64000, 5000]], "type": "Interior - 100mm"}
            wall {"points": [[72000, 0], [72000, 5000]], "type": "Timber Frame - 134mm"}
            door {"at": [62000, 0], "type": "Single 800 x 2100"}
            door {"at": [64000, 2500], "type": "Single 800 x 2100"}
            type {"category": "floor", "name": "Joists", "layers": [{"function": "substrate", "material": "Timber", "thickness": 18}, {"function": "structure", "material": "Timber", "thickness": 184}]}
            type {"category": "roof", "name": "Rafters", "layers": [{"function": "substrate", "material": "Timber", "thickness": 18}, {"function": "structure", "material": "Timber", "thickness": 184}]}
            floor {"boundary": [[60000, 0], [84000, 0], [84000, 5000], [60000, 5000]], "type": "Joists"}
            roof {"footprint": [[60000, 0], [84000, 0], [84000, 5000], [60000, 5000]], "type": "Rafters", "offset": 2400}
            room {"point": [62000, 2500], "name": "Far"}
            room {"point": [78000, 2500], "name": "Farther"}
            tag {}"#,
        )
        .unwrap();
        // The far building's wall, floor and roof are framed: their members are drawn again with them.
        for kind in ["wall", "floor", "roof"] {
            let last = of_kind(&s, kind).last().copied().unwrap();
            s.execute("frame", &json!({"id": last, "type": crate::framing::DEFAULT_TYPE})).unwrap();
        }
        let level = s.model.levels().into_iter().next().unwrap().0;
        (s, level)
    }

    fn of_kind(s: &Session, kind: &str) -> Vec<Id> {
        s.model.elements.iter().filter(|(_, e)| e.category() == kind).map(|(id, _)| *id).collect()
    }

    /// Each edit of `edits` run, the plan drawn again after it from the draw before (the twin in [`draw_kept`] holds it to the whole
    /// plan), and its pixels compared with the whole plan's; how many were drawn again rather than whole.
    fn edits(s: &mut Session, level: Id, view: View, ceiling: bool, edits: &[(&str, serde_json::Value)]) -> usize {
        let (_, mut kept) = super::super::draw_near_kept(&s.model, level, view, ceiling, None);
        let mut again = 0;
        for (command, params) in edits {
            s.execute(command, params).unwrap_or_else(|e| panic!("{command} {params}: {e}"));
            let (d, k) = super::super::draw_near_kept(&s.model, level, view, ceiling, Some(kept));
            again += usize::from(k.again);
            let whole = if ceiling { draw_ceiling_near(&s.model, level, view) } else { draw_near(&s.model, level, view) };
            assert!(rgba(&d, None).unwrap() == rgba(&whole, None).unwrap(), "after {command} {params}: other pixels than the whole plan's");
            kept = k;
        }
        again
    }

    #[test]
    fn a_plan_drawn_again_after_an_edit_is_the_whole_plan_drawn_again() {
        let (s, level) = house();
        let fit = plan_fit(&s.model, level, 900, 600, false);
        for (zoom, at) in [(1.0, (fit.cx, fit.cy)), (6.0, (64000.0, 2500.0)), (3.0, (5000.0, 3500.0))] {
            let view = View { scale: fit.scale * zoom, cx: at.0, cy: at.1, ..fit };
            for ceiling in [false, true] {
                let (mut s, level) = house();
                let list = list(&s);
                let again = edits(&mut s, level, view, ceiling, &list);
                assert!(again * 2 >= list.len(), "zoom {zoom}, ceiling {ceiling}: only {again} of {} edits drawn again", list.len());
            }
        }
    }

    /// Edits of the house: walls, doors, rooms, components and tags moved, made and deleted, undone and done again.
    fn list(s: &Session) -> Vec<(&'static str, serde_json::Value)> {
        let walls = of_kind(s, "wall");
        let doors = of_kind(s, "door");
        let rooms = of_kind(s, "room");
        let components = of_kind(s, "component");
        let tags = of_kind(s, "tag");
        vec![
            ("move", json!({"ids": [walls[0]], "by": [0, 120]})),
            ("move", json!({"ids": [walls[walls.len() - 1]], "by": [250, 0]})),
            ("move", json!({"ids": [doors[0]], "by": [300, 0]})),
            ("delete", json!({"ids": [doors[doors.len() - 1]]})),
            ("undo", json!({})),
            ("redo", json!({})),
            ("modify", json!({"ids": [rooms[0]], "name": "Kitchen again"})),
            ("move", json!({"ids": [rooms[1]], "by": [400, 300]})),
            ("move", json!({"ids": [components[0]], "by": [200, 200]})),
            ("move", json!({"ids": [tags[0]], "by": [500, 0]})),
            ("wall", json!({"points": [[61000, 1000], [63000, 1000]], "type": "Interior - 100mm"})),
            ("wall", json!({"points": [[1000, 3500], [4000, 3500]], "type": "Interior - 100mm"})),
            ("delete", json!({"ids": [walls[1]]})),
            ("undo", json!({})),
            ("door", json!({"at": [68000, 5000], "type": "Single 800 x 2100"})),
            ("room", json!({"point": [68000, 2500], "name": "Between"})),
            // Tagged, a room gives up its own label, and has it back.
            ("tag", json!({"ids": [rooms[1]], "type": "Room Name and Area"})),
            ("undo", json!({})),
            ("redo", json!({})),
            ("tag", json!({"ids": [rooms[0]]})),
        ]
    }

    /// A column made as a family is cut in its turn among the walls: the plan drawn again after an edit of it, or of the wall
    /// beside it, is the whole plan, and works out the cut of no column whose shape stayed as it was.
    #[test]
    fn a_column_made_as_a_family_beside_a_wall_is_drawn_again_as_the_whole_plan() {
        let (mut s, level) = house();
        let square =
            |lo: &str, hi: &str, from: &str, to: &str| json!({"profile": [[lo, lo], [hi, lo], [hi, hi], [lo, hi]], "from": from, "to": to});
        let post = json!({"name": "Post", "category": "column", "types": {"A": {}, "B": {"Width": 320}},
            "parameters": [{"name": "Width", "kind": "length", "value": 200}, {"name": "Height", "kind": "length", "value": 2400, "instance": true}],
            "forms": [square("0", "Width + 100", "0", "200"), square("50", "Width + 50", "200", "Height")]});
        s.execute("family", &post).unwrap();
        s.script(
            r#"column {"family": "Post", "at": [66000, 4700]}
            column {"family": "Post", "at": [67000, 2500]}
            column {"family": "Post", "at": [68000, 2500]}"#,
        )
        .unwrap();
        let columns: Vec<Id> = s.model.elements.iter().filter(|(_, e)| s.model.filed_category(e) == "column").map(|(id, _)| *id).collect();
        let post = *columns.iter().find(|id| matches!(&s.model.elements[id], Element::Component(c) if c.at.0 == 66000.0)).unwrap();
        let walls = of_kind(&s, "wall");
        let beside = *walls.iter().find(|id| matches!(&s.model.elements[id], Element::Wall(w) if w.start.0 == 64000.0)).unwrap();
        let fit = plan_fit(&s.model, level, 900, 600, false);
        let view = View { scale: fit.scale * 4.0, cx: 66000.0, cy: 3000.0, ..fit };
        let made = || crate::derived::COLUMN_CUTS_MADE.with(std::cell::Cell::get);
        draw_near(&s.model, level, view);
        let before = made();
        let moves = [("move", json!({"ids": [post], "by": [300, 150]})), ("move", json!({"ids": [beside], "by": [400, 0]}))];
        assert!(edits(&mut s, level, view, false, &moves) > 0);
        assert_eq!(made(), before, "nothing changed any column's shape");
        let list = [
            ("modify", json!({"id": post, "type": "B"})),
            ("modify", json!({"id": post, "height": 900})),
            ("undo", json!({})),
            ("delete", json!({"ids": [beside]})),
            ("delete", json!({"ids": [post]})),
        ];
        assert!(edits(&mut s, level, view, false, &list) > 0);
        assert!(made() > before, "another type is another cut");
    }

    /// A plane's name cuts the traces it lies on and keeps off an elevation mark: drawn again, each piece of a cut trace is in its
    /// place and the names stand where the whole plan puts them.
    #[test]
    fn named_planes_cut_and_beside_a_mark_are_drawn_again_as_the_whole_plan() {
        let mut s = Session::new();
        s.script(
            r#"reference_plane {"start": [0, 0], "end": [4000, 0], "name": "Axis"}
            reference_plane {"start": [4200, -3000], "end": [4200, 3000], "name": "Cross"}
            elevation {"start": [-600, -500], "end": [-600, 500]}"#,
        )
        .unwrap();
        let level = s.model.levels().into_iter().next().unwrap().0;
        let view = View { scale: 0.1, cx: 2000.0, cy: 0.0, ..plan_fit(&s.model, level, 900, 600, false) };
        let (planes, marks) = (of_kind(&s, "refplane"), of_kind(&s, "elevation"));
        let list = [
            ("move", json!({"ids": [planes[0]], "by": [0, 100]})),
            ("move", json!({"ids": [marks[0]], "by": [100, 0]})),
            ("delete", json!({"ids": [marks[0]]})),
            ("undo", json!({})),
        ];
        assert!(edits(&mut s, level, view, false, &list) > 0);
    }

    #[test]
    fn what_reaches_the_whole_plan_draws_it_whole() {
        let (mut s, level) = house();
        let view = plan_fit(&s.model, level, 900, 600, false);
        let (_, kept) = super::super::draw_near_kept(&s.model, level, view, false, None);
        // The plan's level moved: everything it shows is elsewhere.
        s.execute("modify", &json!({"ids": [level], "elevation": 200})).unwrap();
        let (_, kept) = super::super::draw_near_kept(&s.model, level, view, false, Some(kept));
        assert!(!kept.again);
        // A type changed: what draws in it is drawn otherwise.
        s.execute("move", &json!({"ids": [of_kind(&s, "wall")[0]], "by": [0, 50]})).unwrap();
        let (_, kept) = super::super::draw_near_kept(&s.model, level, view, false, Some(kept));
        assert!(kept.again);
        // Another view: drawn whole.
        let moved = View { cx: view.cx + 100.0, ..view };
        let (_, kept) = super::super::draw_near_kept(&s.model, level, moved, false, Some(kept));
        assert!(!kept.again);
    }

    /// A framed wall's studs are drawn after every wall's layers: an edit away from the wall keeps them, and one that draws the
    /// wall again draws them once.
    #[test]
    fn framed_walls_keep_their_studs_when_a_plan_is_drawn_again() {
        let mut s = Session::new();
        s.script(
            r#"wall {"points": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]], "closed": true, "type": "Timber Frame - 134mm"}
            window {"at": [3000, 0]}
            door {"at": [6000, 2000]}"#,
        )
        .unwrap();
        let walls = of_kind(&s, "wall");
        for wall in walls {
            s.execute("frame", &json!({"id": wall, "type": crate::framing::DEFAULT_TYPE})).unwrap();
        }
        let level = s.model.levels().into_iter().next().unwrap().0;
        let view = plan_fit(&s.model, level, 900, 600, false);
        let studs = |d: &Drawing| d.subs.iter().filter(|s| s.is_some()).count();
        assert!(studs(&draw_near(&s.model, level, view)) > 0, "the plan draws no studs to lose");
        let (window, door) = (of_kind(&s, "window")[0], of_kind(&s, "door")[0]);
        let list = [
            ("tag", json!({"ids": [window]})),
            ("tag", json!({"ids": [door]})),
            ("undo", json!({})),
            ("text", json!({"at": [3000, 2000], "text": "Kitchen"})),
            ("move", json!({"ids": [window], "by": [400, 0]})),
        ];
        assert!(edits(&mut s, level, view, false, &list) > 0, "every edit drew the whole plan");
    }

    #[test]
    fn line_style_cap_change_is_detected_and_matches_whole_plan() {
        let mut s = Session::new();
        s.execute("line_style", &json!({"name": "Cap Test", "pen": 8, "color": "#112233", "cap": "square"})).unwrap();
        s.execute("detail_line", &json!({"points": [[0, 0], [3000, 0]], "style": "Cap Test"})).unwrap();
        let level = s.model.levels().into_iter().next().unwrap().0;
        let view = plan_fit(&s.model, level, 600, 400, false);
        let (d_square, kept) = super::super::draw_near_kept(&s.model, level, view, false, None);
        // Changing cap on a line style must produce a different drawing and match a whole-plan redraw.
        s.execute("line_style", &json!({"name": "Cap Test", "cap": "diamond"})).unwrap();
        let (d_diamond, _) = super::super::draw_near_kept(&s.model, level, view, false, Some(kept));
        let whole = draw_near(&s.model, level, view);
        assert!(first_difference(&d_square, &d_diamond).is_some(), "cap change must be detected by first_difference");
        assert!(first_difference(&d_diamond, &whole).is_none(), "cached redraw must match whole plan after cap change");
        assert!(rgba(&d_diamond, None).unwrap() == rgba(&whole, None).unwrap());
    }
}
