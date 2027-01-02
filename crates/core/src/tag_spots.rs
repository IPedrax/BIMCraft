//! Clear spots for tags: where a tag's words stand when what is drawn there already is in their way.
//!
//! Worked out when a tag is placed and when asked (`tag_arrange`), never while drawing. The plan about the tags alone is drawn, as it
//! prints ([`render::draw_just`]), and what it draws is what is in the way: so whatever comes to be drawn in a plan is kept clear of
//! without a word here.

use crate::geom::P2;
use crate::ids::{Guid, Id};
use crate::model::{Element, Model, Tag};
use crate::render::{self, Drawing, Part, Prim, View};
use crate::rooms::Rooms;
use crate::sheet::DENSITY;
use std::collections::{BTreeMap, BTreeSet};

/// How far boxes may lie over each other and still read, pixels of a sheet's drawing.
const LAP: f32 = 0.5;

/// How far from a point an element drawn at it may reach, mm; and how far the words of a tag or a room from where they stand, pixels.
const REACH: f64 = 4000.0;
const WORDS: f64 = 400.0;

/// How many tags sent from their usual place have others make way, at most: what a hand draws or a paste brings.
const WAYS: usize = 64;

/// The side of a cell of [`Taken`], the same pixels, and the most cells a side of a box may take before it is looked at for every tag.
const CELL: f32 = 60.0;
const MAX_CELLS: i32 = 40;

/// The most tags placed at once for which only what is by each is drawn: past that, all that is about them is.
const FEW: usize = 40;

/// Left, top, right, bottom.
type Rect = [f32; 4];

/// A box taken, by what element, and whether a tag may lie over it where no other spot is clear: over furniture and fixtures, words read.
type Held = (Rect, Option<Id>, bool);

fn over(a: Rect, b: Rect) -> bool {
    a[0] + LAP < b[2] && b[0] + LAP < a[2] && a[1] + LAP < b[3] && b[1] + LAP < a[3]
}

/// What is taken of a plan, by where it is, and by what element.
#[derive(Default)]
struct Taken {
    cells: BTreeMap<(i32, i32), Vec<Held>>,
    wide: Vec<Held>,
}

impl Taken {
    fn cells(r: Rect) -> Option<(std::ops::RangeInclusive<i32>, std::ops::RangeInclusive<i32>)> {
        let [x0, y0, x1, y1] = r.map(|v| (v / CELL).floor() as i32);
        (x1.saturating_sub(x0) < MAX_CELLS && y1.saturating_sub(y0) < MAX_CELLS).then_some((x0..=x1, y0..=y1))
    }

    fn take(&mut self, r: Rect, by: Option<Id>, loose: bool) {
        if !r.iter().all(|v| v.is_finite()) {
            return;
        }
        match Taken::cells(r) {
            Some((xs, ys)) => {
                for x in xs {
                    for y in ys.clone() {
                        self.cells.entry((x, y)).or_default().push((r, by, loose));
                    }
                }
            }
            None => self.wide.push((r, by, loose)),
        }
    }

    /// The elements that take some of `r`, each once.
    fn over(&self, r: Rect) -> BTreeSet<Id> {
        let near: Vec<&Held> = match Taken::cells(r) {
            Some((xs, ys)) => xs.flat_map(|x| ys.clone().map(move |y| (x, y))).filter_map(|c| self.cells.get(&c)).flatten().collect(),
            None => self.cells.values().flatten().collect(),
        };
        near.into_iter().chain(&self.wide).filter(|(t, ..)| over(*t, r)).filter_map(|(_, by, _)| *by).collect()
    }

    /// Whether nothing but `own` takes any of `r`, or nothing that a tag may not lie over where `loosely`.
    fn free(&self, r: Rect, own: Option<Id>, loosely: bool) -> bool {
        let lies = |(t, by, loose): &Held| (own.is_none() || *by != own) && !(loosely && *loose) && over(*t, r);
        !self.wide.iter().any(lies)
            && match Taken::cells(r) {
                Some((mut xs, ys)) => !xs.any(|x| ys.clone().any(|y| self.cells.get(&(x, y)).is_some_and(|there| there.iter().any(lies)))),
                None => !self.cells.values().flatten().any(lies),
            }
    }
}

/// The box of what `prim` draws; none for nothing.
pub(crate) fn box_of(prim: &Prim) -> Option<Rect> {
    let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    let mut take = |(x, y): (f32, f32)| b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
    for p in prim.paint() {
        match p {
            Prim::Fill { rings, .. } => rings.iter().flatten().copied().for_each(&mut take),
            Prim::Line { pts, .. } => pts.iter().copied().for_each(&mut take),
            Prim::Image { at, width, height, .. } => [*at, (at.0 + *width as f32, at.1 + *height as f32)].into_iter().for_each(&mut take),
            Prim::Text { .. } => {}
        }
    }
    (b[0] <= b[2] && b[1] <= b[3]).then_some(b)
}

/// Whether a tag keeps clear of what draws `prim`, `part` of `owner`: of all lettering, of openings, columns and components whole, and of the
/// shapes of marks (a tag's box, a grid's head), not of their lines. A wall's lines, hatching and detail lines read under a tag.
fn in_the_way(m: &Model, owner: Option<Id>, part: Part, prim: &Prim) -> bool {
    if part == Part::Text || matches!(prim, Prim::Text { .. }) {
        return true;
    }
    match owner.and_then(|id| m.elements.get(id)) {
        Some(Element::Door(_) | Element::Window(_) | Element::Component(_) | Element::Column(_) | Element::StructuralColumn(_)) => true,
        Some(
            Element::Tag(_)
            | Element::Text(_)
            | Element::Annotation(_)
            | Element::Table(_)
            | Element::GraphicLegend(_)
            | Element::Spot(_)
            | Element::NorthArrow(_)
            | Element::Grid(_)
            | Element::Section(_)
            | Element::Elevation(_)
            | Element::DetailView(_),
        ) => matches!(prim, Prim::Fill { .. } | Prim::Line { closed: true, .. } | Prim::Image { .. }),
        _ => false,
    }
}

/// Whether a tag reads over `part` of `owner`, where no spot is clear of it: a component, but for its lettering.
fn reads_over(m: &Model, owner: Option<Id>, part: Part) -> bool {
    part != Part::Text && owner.is_some_and(|id| matches!(m.elements.get(id), Some(Element::Component(_))))
}

/// The elements of plan `plan` that may draw something in one of `boxes` of `view`: the openings, columns and components near them, and
/// whatever else the plan draws there but walls, which letter nothing: a kind is left out by name, so one that comes to letter in plans
/// is kept clear of without a word here. Found by place, without looking at the rest of the storey.
fn by(m: &Model, plan: Guid, view: &View, boxes: &[Rect]) -> BTreeSet<Id> {
    let lookup = m.lookup();
    let level = m.plan_level(plan).map_or(plan, |l| m.guid(l));
    // In the model: each box's own, and a door's swing or a component's size about it.
    let near: Vec<(P2, f64)> = (boxes.iter())
        .map(|b| {
            (view.mm(((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0)), f64::from((b[2] - b[0]).hypot(b[3] - b[1])) / 2.0 / view.scale + REACH)
        })
        .filter(|(at, r)| at.0.is_finite() && at.1.is_finite() && r.is_finite())
        .collect();
    let close = |p: P2, more: f64| near.iter().any(|(at, r)| at.dist(p) <= r + more);
    let squares: Vec<[f64; 4]> = near.iter().map(|(at, r)| [at.0 - r, at.1 - r, at.0 + r, at.1 + r]).collect();
    let thickest = m.types.wall.values().map(|t| t.thickness.abs()).filter(|t| t.is_finite()).fold(0.0, f64::max);
    let mut out: BTreeSet<Id> = BTreeSet::new();
    for wall in lookup.walls_near_any(&squares, thickest + 1.0) {
        out.extend(lookup.referrers(&m.guid(wall)).filter(|id| matches!(m.elements.get(*id), Some(Element::Door(_) | Element::Window(_)))));
    }
    for on in lookup.levels() {
        for (at, r) in &near {
            out.extend(lookup.components_near(m.guid(on), *at, *r));
        }
    }
    out.extend(
        lookup.columns_between(f64::NEG_INFINITY, f64::INFINITY).into_iter().filter(|id| m.anchor(*id).is_none_or(|p| close(p, 0.0))),
    );
    // The plan's own annotation, and its level's or its parent's.
    let parent = match m.elements.get(plan) {
        Some(Element::PlanView(v)) => v.parent,
        _ => None,
    };
    let of_plan: Vec<Id> = [plan, level].into_iter().chain(parent).flat_map(|v| lookup.referrers(&v).collect::<Vec<_>>()).collect();
    out.extend(crate::render::near_in_plan(m, plan, &squares, of_plan, |e| match e {
        // Found above, those there are.
        Element::Door(_) | Element::Window(_) | Element::Component(_) | Element::Column(_) | Element::StructuralColumn(_) => false,
        Element::Wall(_) | Element::Tag(_) => false,
        Element::Room(r) => close(r.point, WORDS / view.scale),
        _ => true,
    }));
    out.extend(crate::render::tags_of_level(m, &lookup, level));
    out.retain(|id| match m.elements.get(*id) {
        Some(Element::Tag(t)) => m.tag_head(t).is_some_and(|(_, head)| close(head, WORDS / view.scale)),
        _ => true,
    });
    out.extend(["section", "elevation", "detail"].into_iter().flat_map(|c| lookup.rare(c)));
    out.extend(lookup.grids());
    out
}

/// Where a tag stands: `offset`, or where its type puts it; and whether nothing is in its way there.
#[derive(Debug, PartialEq)]
pub(crate) struct Found {
    pub offset: Option<P2>,
    pub clear: bool,
}

/// The first clear spot of each of `tags`, all in one plan: where its type puts it, else the other sides of what it names, else farther
/// out, a room's within the room. They keep clear of what the plan draws and of each other, in order; `moving` are those of them in the
/// model already. With no such spot, the first over nothing but furniture and fixtures, as in a furnished room; with none of those
/// either, where its type puts it, not clear. None of a tag of no type, or whose element has no place.
pub(crate) fn clear(m: &Model, tags: &[&Tag], moving: &BTreeSet<Id>) -> Vec<Option<Found>> {
    let none = || tags.iter().map(|_| None).collect();
    let Some(first) = tags.first() else { return Vec::new() };
    let Some(plan) = first.view.or_else(|| m.elements.get(first.host).and_then(|e| m.level_of(e))) else { return none() };
    let spots: Vec<Vec<P2>> = tags.iter().map(|t| m.tag_spots(t)).collect();
    if m.vertical_view(plan) {
        return in_column(m, plan, tags, &spots, moving);
    }
    let mut around = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for (t, spots) in tags.iter().zip(&spots) {
        let Some(anchor) = m.tag_anchor(t) else { continue };
        for p in spots.iter().map(|s| anchor + *s).chain([anchor]) {
            around = [around[0].min(p.0), around[1].min(p.1), around[2].max(p.0), around[3].max(p.1)];
        }
    }
    let Some(view) = paper(m, plan, around) else { return none() };
    let whole = || among(m, tags, &spots, moving, &render::draw_just(m, plan, view, first.ceiling));
    if tags.len() > FEW {
        return whole();
    }
    let rooms = Rooms::new(m);
    let blank = render::draw_only(m, plan, view, first.ceiling, &BTreeSet::new());
    let boxes: Vec<Rect> = (tags.iter().zip(&spots))
        .filter_map(|(t, spots)| {
            let anchor = m.tag_anchor(t)?;
            let each = spots.iter().map(|s| placed(&blank, m, t, &rooms, anchor, *s));
            each.reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])])
        })
        .collect();
    let found = among(m, tags, &spots, moving, &render::draw_only(m, plan, view, first.ceiling, &by(m, plan, &view, &boxes)));
    // Its twin, which tests hold it to: the same spots, looked for in all the plan draws there.
    #[cfg(test)]
    assert_eq!(found, whole(), "clear spots among what is by the tags aren't those of the whole plan");
    found
}

/// [`clear`] in section or elevation `plan`: each clear of the view's other tags, one under another by what they name.
fn in_column(m: &Model, plan: Guid, tags: &[&Tag], spots: &[Vec<P2>], moving: &BTreeSet<Id>) -> Vec<Option<Found>> {
    let scale = DENSITY / crate::graphics::scale_of(m, plan);
    if !scale.is_finite() || scale <= 0.0 {
        return tags.iter().map(|_| None).collect();
    }
    let d = Drawing::new(View { cx: 0.0, cy: 0.0, scale, width: 1, height: 1, angle: 0.0 });
    let rooms = Rooms::new(m);
    let mut taken = Taken::default();
    for id in m.lookup().referrers(&plan).filter(|id| !moving.contains(id)) {
        if let Some(Element::Tag(t)) = m.elements.get(id)
            && let Some(anchor) = m.tag_anchor(t)
        {
            taken.take(placed(&d, m, t, &rooms, anchor, m.tag_place(t)), Some(id), false);
        }
    }
    (tags.iter().zip(spots))
        .map(|(t, spots)| {
            let anchor = m.tag_anchor(t)?;
            let boxes: Vec<(usize, P2, Rect)> =
                spots.iter().enumerate().map(|(k, s)| (k, *s, placed(&d, m, t, &rooms, anchor, *s))).collect();
            let found = boxes.iter().copied().find(|(_, _, b)| taken.free(*b, None, false));
            let (k, s, b) = found.or_else(|| boxes.first().copied())?;
            taken.take(b, None, false);
            Some(Found { offset: (k > 0).then_some(s), clear: found.is_some() })
        })
        .collect()
}

/// [`clear`] in drawing `d` of their plan, which draws what may be in their way: `spots` are those each may take, in order.
fn among(m: &Model, tags: &[&Tag], spots: &[Vec<P2>], moving: &BTreeSet<Id>, d: &Drawing) -> Vec<Option<Found>> {
    let Some(first) = tags.first() else { return Vec::new() };
    let Some(plan) = first.view.or_else(|| m.elements.get(first.host).and_then(|e| m.level_of(e))) else { return Vec::new() };
    let rooms = Rooms::new(m);
    // A room or an area tagged says no more itself.
    let tagged: BTreeSet<Id> = tags.iter().filter_map(|t| m.elements.id(t.host)).collect();
    let quiet =
        |id: &Id| moving.contains(id) || (tagged.contains(id) && matches!(m.elements.get(*id), Some(Element::Room(_) | Element::Area(_))));
    let mut taken = Taken::default();
    for ((prim, owner), part) in d.prims.iter().zip(&d.owners).zip(&d.parts) {
        if !owner.as_ref().is_some_and(quiet)
            && in_the_way(m, *owner, *part, prim)
            && let Some(b) = box_of(prim)
        {
            taken.take(b, *owner, reads_over(m, *owner, *part));
        }
    }
    let edge = page(m, plan, &d.view);
    (tags.iter().zip(spots))
        .map(|(t, spots)| {
            let anchor = m.tag_anchor(t)?;
            let id = m.elements.id(t.host)?;
            let at = d.view.px(anchor);
            let boxed = |s: P2| placed(d, m, t, &rooms, anchor, s);
            // Within the crop, when what it names is.
            let edge = edge.filter(|e| (e[0]..=e[2]).contains(&at.0) && (e[1]..=e[3]).contains(&at.1));
            let on = |b: Rect| edge.is_none_or(|e| b[0] >= e[0] && b[1] >= e[1] && b[2] <= e[2] && b[3] <= e[3]);
            let within = match m.elements.get(id) {
                Some(Element::Room(r)) => rooms.region(r),
                Some(Element::Area(a)) => rooms.areas().bound(id, a).ok(),
                _ => None,
            };
            let boxes: Vec<(usize, P2, Rect)> = (spots.iter().enumerate())
                .filter(|(k, s)| *k == 0 || within.as_ref().is_none_or(|g| crate::geom::contains(&g.outer, anchor + **s)))
                .map(|(k, s)| (k, *s, boxed(*s)))
                .collect();
            // Its type may put it over what it names, in the middle of it; no other spot is.
            let clear = |loosely| boxes.iter().copied().find(|(k, _, b)| on(*b) && taken.free(*b, (*k == 0).then_some(id), loosely));
            let found = clear(false).or_else(|| clear(true));
            let (k, s, b) = found.or_else(|| boxes.first().copied())?;
            taken.take(b, None, false);
            Some(Found { offset: (k > 0).then_some(s), clear: found.is_some() })
        })
        .collect()
}

/// What to look at before a plan is issued: its tags that can't be read or say nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Checked {
    /// A tag, and the other tag, note or other lettering it lies over.
    pub overlapping: Vec<(Id, Id)>,
    /// Tags with nothing to say, but for those whose family draws a symbol without a label.
    pub empty: Vec<Id>,
    /// Tags the view's crop cuts.
    pub cut: Vec<Id>,
    /// Tags whose leader ends off what they name.
    pub off: Vec<Id>,
    /// What has no tag, of the kinds the plan tags as they are drawn (`tag_drawn.rs`).
    pub missing: Vec<Id>,
    /// What has no tag, of the other kinds the plan tags some of: perhaps meant so, so out of [`Checked::count`].
    pub untagged: Vec<Id>,
    /// What two of its tags name that say the same, of one type: perhaps meant so too, one at each end of a long wall.
    pub twice: Vec<Id>,
}

impl Checked {
    pub fn count(&self) -> usize {
        self.missing.len() + self.overlapping.len() + self.empty.len() + self.cut.len() + self.off.len()
    }
}

/// Whether element `id` is a tag with nothing to say that should say something: not one its family draws as a symbol without a label.
pub(crate) fn silent(m: &Model, id: Id) -> bool {
    let Some(Element::Tag(t)) = m.elements.get(id) else { return false };
    if !matches!(m.tag_text(t).trim(), "" | "?") {
        return false;
    }
    !m.tag_type(t).is_some_and(|ty| ty.wordless(m, &m.tag_words(t, &Rooms::new(m)).values))
}

/// The tags of plan `plan`, or of its ceiling plan, looked over; it changes nothing.
pub fn check(m: &Model, plan: Id, ceiling: bool) -> Checked {
    let mut found = Checked::default();
    let Some(level) = m.plan_level(plan).map(|l| m.guid(l)) else { return found };
    let look = crate::graphics::Look::of(m, plan);
    let tags: Vec<(Id, &Tag)> = (m.elements.iter())
        .filter_map(|(id, e)| match e {
            Element::Tag(t) if m.annotation_in(e, plan, ceiling) && look.shows(*id) => Some((*id, t)),
            _ => None,
        })
        .collect();
    let mut kinds: BTreeSet<String> = BTreeSet::new();
    let mut around = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for (_, t) in &tags {
        if !m.tags_note(t) {
            kinds.extend(m.tag_kinds(t.host).into_iter().next());
        }
        for p in m.tag_head(t).map(|(a, h)| [a, h]).into_iter().flatten() {
            around = [around[0].min(p.0), around[1].min(p.1), around[2].max(p.0), around[3].max(p.1)];
        }
    }
    if let Some(view) = paper(m, plan, around) {
        let d = render::draw_just(m, plan, view, ceiling);
        let rooms = Rooms::new(m);
        let mut lettered = Taken::default();
        let ours: BTreeSet<Id> = tags.iter().map(|(id, _)| *id).collect();
        for ((prim, owner), part) in d.prims.iter().zip(&d.owners).zip(&d.parts) {
            if owner.is_some_and(|id| !ours.contains(&id))
                && (*part == Part::Text || matches!(prim, Prim::Text { .. }))
                && let Some(b) = box_of(prim)
            {
                lettered.take(b, *owner, false);
            }
        }
        let edge = page(m, plan, &view);
        for &(id, t) in &tags {
            let Some(anchor) = m.tag_anchor(t) else { continue };
            let b = placed(&d, m, t, &rooms, anchor, m.tag_place(t));
            found.overlapping.extend(lettered.over(b).into_iter().map(|other| (id, other)));
            lettered.take(b, Some(id), false);
            if edge.is_some_and(|e| b[0] < e[0] - LAP || b[1] < e[1] - LAP || b[2] > e[2] + LAP || b[3] > e[3] + LAP) {
                found.cut.push(id);
            }
        }
    }
    let mut seen: BTreeMap<_, usize> = BTreeMap::new();
    // Each layer of a wall has a note of its own.
    for (_, t) in tags.iter().filter(|(_, t)| t.note.is_none()) {
        let of = m.tagged_unit(t).and_then(|u| u.members.first().map(|id| m.guid(*id))).unwrap_or(t.host);
        *seen.entry((of, t.part, &t.type_name, &t.label)).or_default() += 1;
    }
    found.twice = seen.into_iter().filter(|(_, n)| *n > 1).filter_map(|((host, ..), _)| m.elements.id(host)).collect();
    found.twice.sort_unstable();
    found.twice.dedup();
    for &(id, t) in &tags {
        if silent(m, id) {
            found.empty.push(id);
        }
        if let (Some(host), Some(anchor), Some(end)) =
            (m.elements.id(t.host), m.tag_anchor(t), t.leader_end.filter(|_| t.note.is_none() && !m.tags_material(t)))
            && crate::tag_hosts::on_element(m, host, anchor + end).is_none()
        {
            found.off.push(id);
        }
    }
    found.missing = crate::tag_drawn::missing(m, plan, ceiling);
    let asked: BTreeSet<Id> = found.missing.iter().copied().collect();
    found.untagged =
        crate::tag_types::untagged_in(m, plan, level, ceiling, &|id, _| m.tag_kinds(id).first().is_some_and(|k| kinds.contains(k)));
    found.untagged.retain(|id| !asked.contains(id));
    found
}

/// The view that shows `around` ([x0, y0, x1, y1], mm) of plan `plan` as it prints, a pixel of a sheet's drawing one of its
/// annotation's; none where it isn't of finite numbers.
fn paper(m: &Model, plan: impl crate::ids::Key, [x0, y0, x1, y1]: [f64; 4]) -> Option<View> {
    let scale = DENSITY / crate::graphics::scale_of(m, plan);
    // Turned or not, a square as wide as they are apart shows them all, with room for the words of the outermost.
    let side = ((x1 - x0).hypot(y1 - y0) * scale + 4.0 * f64::from(CELL)).ceil();
    (side.is_finite() && scale.is_finite() && side <= f64::from(u32::MAX)).then(|| View {
        scale,
        cx: (x0 + x1) / 2.0,
        cy: (y0 + y1) / 2.0,
        width: side as u32,
        height: side as u32,
        angle: render::view_angle(m, plan),
    })
}

/// The box of tag `t` in drawing `d`, standing `place` from `anchor`, the point it names.
fn placed(d: &Drawing, m: &Model, t: &Tag, rooms: &Rooms, anchor: P2, place: P2) -> Rect {
    let at = d.view.px(anchor);
    let b = render::tag_box(d, m, &Tag { offset: Some(place), ..t.clone() }, rooms, anchor);
    [b[0] * d.k + at.0, b[1] * d.k + at.1, b[2] * d.k + at.0, b[3] * d.k + at.1]
}

/// The edge of plan `plan`'s crop as `view` shows it; none where it has none, or it lies turned on the paper.
fn page(m: &Model, plan: impl crate::ids::Key, view: &View) -> Option<Rect> {
    if view.angle != 0.0 || crate::scope_box::crop_turn(m, plan).is_some_and(|t| t != 0.0) {
        return None;
    }
    let [lo, hi] = m.shown_crop(plan)?;
    let ((x0, y0), (x1, y1)) = (view.px(P2(lo.0, hi.1)), view.px(P2(hi.0, lo.1)));
    Some([x0, y0, x1, y1])
}

/// How freely tag `t` may stand elsewhere than where its type puts it: by a thing at a point least, along a wall or a run more, in a room
/// most.
fn slack(m: &Model, t: &Tag) -> u8 {
    match m.elements.get(t.host) {
        Some(Element::Room(_) | Element::Area(_)) => 2,
        Some(e) if matches!(e, Element::Wall(_)) || e.run().is_some() => 1,
        _ => 0,
    }
}

/// Tags `ids` each put in its first clear spot, those of a type that nobody has moved, or all of a type where `moved`. The ones
/// that went somewhere else, and the ones for which there is no clear spot.
fn arrange_these(m: &mut Model, ids: &[Id], moved: bool) -> (Vec<Id>, Vec<Id>) {
    let mut plans: BTreeMap<(Option<crate::ids::Guid>, bool), Vec<Id>> = BTreeMap::new();
    for &id in ids {
        if let Some(Element::Tag(t)) = m.elements.get(id)
            && m.tag_type(t).is_some()
            && (m.tags_material(t) || !t.view.is_some_and(|v| m.vertical_view(v)))
            && (moved || t.found || t.offset.is_none())
        {
            let plan = t.view.or_else(|| m.elements.get(t.host).and_then(|e| m.level_of(e)));
            plans.entry((plan, t.ceiling)).or_default().push(id);
        }
    }
    let (mut went, mut crowded) = (Vec::new(), Vec::new());
    for mut among in plans.into_values() {
        // Those with the fewest good spots first: a wall's tag can go along its wall, and stands clear of its doors'.
        among.sort_by_key(|id| match m.elements.get(*id) {
            Some(Element::Tag(t)) => slack(m, t),
            _ => 0,
        });
        let moving: BTreeSet<Id> = among.iter().copied().collect();
        let tags: Vec<&Tag> =
            among.iter().filter_map(|id| if let Some(Element::Tag(t)) = m.elements.get(*id) { Some(t) } else { None }).collect();
        let found = clear(m, &tags, &moving);
        for (id, found) in among.iter().zip(found) {
            let Some(found) = found else { continue };
            if !found.clear {
                crowded.push(*id);
            }
            if let Some(Element::Tag(t)) = m.elements.get(*id)
                && (t.offset, t.found) != (found.offset, found.offset.is_some())
                && let Some(Element::Tag(t)) = m.elements.get_mut(*id)
            {
                (t.offset, t.found) = (found.offset, found.offset.is_some());
                went.push(*id);
            }
        }
    }
    (went, crowded)
}

/// [`arrange_these`]; and where one of them by a door or another thing at a point had to leave its usual place to tags that can stand
/// elsewhere along their wall or in their room, which nobody has moved, those make way: so a wall's tag, there before its doors were
/// drawn, does not send theirs off.
pub(crate) fn arrange(m: &mut Model, ids: &[Id], moved: bool) -> (Vec<Id>, Vec<Id>) {
    let (mut went, mut crowded) = arrange_these(m, ids, moved);
    let sent: Vec<Id> =
        ids.iter().copied().filter(|id| matches!(m.elements.get(*id), Some(Element::Tag(t)) if t.found && slack(m, t) == 0)).collect();
    // As many as a hand or a paste makes; past that Arrange Tags looks at them together.
    for id in sent.into_iter().take(WAYS) {
        let Some(Element::Tag(t)) = m.elements.get(id) else { continue };
        let Some(way) = make_way(m, t, Some(id)) else { continue };
        for (id, offset) in way.into_iter().chain([(id, None)]) {
            if let Some(Element::Tag(t)) = m.elements.get_mut(id) {
                (t.offset, t.found) = (offset, offset.is_some());
                went.push(id);
            }
        }
        crowded.retain(|c| *c != id);
    }
    went.sort_unstable();
    went.dedup();
    (went, crowded)
}

/// Where the tags over the place tag `t`'s type gives it (`t` is `id` where the model has it) go for `t` to stand there: each its first
/// other clear spot. None where nothing has to, or one of them can't.
fn make_way(m: &Model, t: &Tag, id: Option<Id>) -> Option<Vec<(Id, Option<P2>)>> {
    let those = in_place_of(m, t, id);
    if those.is_empty() {
        return None;
    }
    let others = those.iter().filter_map(|id| if let Some(Element::Tag(t)) = m.elements.get(*id) { Some(t) } else { None });
    let tags: Vec<&Tag> = std::iter::once(t).chain(others).collect();
    let found = clear(m, &tags, &those.iter().copied().chain(id).collect());
    let mut found = found.into_iter().map(|f| f.filter(|f| f.clear).map(|f| f.offset));
    (found.next()? == Some(None)).then_some(())?;
    those.into_iter().zip(found).map(|(id, f)| Some((id, f?))).collect()
}

/// The tags over the place tag `t`'s type gives it, when each of them has more room to stand elsewhere and nobody has moved it.
fn in_place_of(m: &Model, t: &Tag, id: Option<Id>) -> Vec<Id> {
    let level = m.elements.get(t.host).and_then(|e| m.level_of(e));
    let (Some(plan), Some(anchor)) = (t.view.or(level), m.tag_anchor(t)) else { return Vec::new() };
    let usual = m.tag_usual_place(t);
    let at = anchor + usual;
    let Some(view) = paper(m, plan, [at.0, at.1, at.0, at.1]) else { return Vec::new() };
    let (d, rooms) = (Drawing::new(view), Rooms::new(m));
    let ours = placed(&d, m, t, &rooms, anchor, usual);
    let lookup = m.lookup();
    let mut near: BTreeSet<Id> = lookup.referrers(&plan).collect();
    if let Some(level) = m.plan_level(plan).map(|l| m.guid(l)) {
        near.extend(render::tags_of_level(m, &lookup, level));
    }
    let mut out = Vec::new();
    for other in near {
        let Some(Element::Tag(o)) = m.elements.get(other).filter(|e| Some(other) != id && m.annotation_in(e, plan, t.ceiling)) else {
            continue;
        };
        let Some((from, head)) = m.tag_head(o).filter(|(_, head)| head.dist(at) <= WORDS / view.scale) else { continue };
        if !over(placed(&d, m, o, &rooms, from, head - from), ours) {
            continue;
        }
        if slack(m, o) == 0 || m.tag_type(o).is_none() || !(o.found || o.offset.is_none()) || o.ceiling != t.ceiling {
            return Vec::new();
        }
        out.push(other);
    }
    out
}

impl Model {
    /// Where new tag `t` would be put: none, where its type puts it; else the clear spot found for it.
    pub fn clear_spot(&self, t: &Tag) -> Option<P2> {
        if t.offset.is_some() || (t.view.is_some_and(|v| self.vertical_view(v)) && !self.tags_material(t)) {
            return t.offset;
        }
        let offset = clear(self, &[t], &BTreeSet::new()).into_iter().flatten().next()?.offset?;
        // What is there makes way for it, as [`arrange`] has it.
        (slack(self, t) > 0 || make_way(self, t, None).is_none()).then_some(offset)
    }
}
