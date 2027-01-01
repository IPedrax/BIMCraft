//! What each placed view shows, as a box, kept with the model: a sheet frames a view by it, and asking it of the elements costs a
//! section of a large building tenths of a second. After an edit a box is carried on to the changed model wherever nothing
//! that changed reaches its edge ([`carry`]), and asked again only where something does.

use std::collections::{BTreeMap, BTreeSet};

use super::{Work, turn};
use crate::geom::P2;
use crate::graphics::Look;
use crate::ids::{Changed, Guid, Id};
use crate::model::{Element, Model};
use crate::render::{self, Crop};
use crate::view3d::{self, update};

/// The most elements an edit changes for each to be asked how far it reaches: past it, the views are asked whole.
const MOST: usize = 200;
/// How near a box's edge something reaches it, mm.
const EDGE: f64 = 1e-6;
/// How near an edge something may be what made it, mm: a level's stretch is kept to the micron.
const NEAR: f64 = 2e-3;

pub(crate) type Rect = [P2; 2];

std::thread_local! {
    static ASKED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// How many times this thread asked a whole view what it shows to frame it on a sheet: what the tests hold edits to.
#[doc(hidden)]
pub fn views_asked() -> u64 {
    ASKED.with(std::cell::Cell::get)
}

/// What a view on a sheet is framed by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Kept {
    /// The box round what it shows; none for a view that shows nothing.
    pub(crate) shown: Option<Rect>,
    /// What the levels of a section or an elevation stretch over in plan ([`Model::model_extent`]), which says where they
    /// end and which of them it sees.
    pub(crate) levels: Option<Rect>,
}

/// Whether every box carried on is held to one asked afresh, in a build with debug assertions: the tests outside this crate set it.
#[doc(hidden)]
pub static HELD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The box round what drawn view `view` shows, as it lies on its paper: a plan's points turned as the plan is, a section's along
/// its line and up, without the room of its level heads. The outer none is for what isn't a drawn view, the inner for one
/// that shows nothing. None too for a cropped section, elevation or detail of one, framed by its crop.
pub(super) fn shown(m: &Model, work: &Work, view: Guid) -> Option<Option<Rect>> {
    kept(m, work, view).map(|k| k.shown)
}

fn kept(m: &Model, work: &Work, view: Guid) -> Option<Kept> {
    m.derived.view_box(m, view, || {
        ASKED.with(|n| n.set(n.get() + 1));
        ask(m, work, view)
    })
}

fn ask(m: &Model, work: &Work, view: Guid) -> Option<Kept> {
    let angle = render::view_angle(m, view);
    let pts: Vec<P2> = match m.elements.get(view)? {
        // A plan turned to true north takes the paper it turned takes: its points as they lie on the sheet.
        Element::Level(_) | Element::PlanView(_) => render::plan_extent(m, view).into_iter().map(|p| turn(p, angle)).collect(),
        // Cropped, what it has is its crop: `render::section_crop_on_paper` frames it.
        _ if m.section_geometry(view).is_some_and(|v| v.crop.is_some()) => return None,
        Element::Section(_) | Element::Elevation(_) => {
            let work = work.of(m, view);
            return Some(Kept { shown: Some(render::section_extent_bare(m, &work, view)?), levels: work.level_extent(m) });
        }
        Element::DetailView(_) => render::detail_extent(m, view)?.into_iter().map(|p| turn(p, angle)).collect(),
        Element::DraftingView(_) => render::drafting_extent(m, view)?.into_iter().collect(),
        _ => return None,
    };
    Some(Kept { shown: round(&pts), levels: None })
}

fn round(pts: &[P2]) -> Option<Rect> {
    let first = *pts.first()?;
    Some(pts.iter().fold([first, first], |[lo, hi], p| [P2(lo.0.min(p.0), lo.1.min(p.1)), P2(hi.0.max(p.0), hi.1.max(p.1))]))
}

/// Whether view `view` shows no more and no less than its crop, whatever the model has in it.
fn cropped(m: &Model, view: Guid) -> bool {
    match m.elements.get(view) {
        Some(Element::Level(_) | Element::PlanView(_)) => Crop::of(m, view).is_some(),
        Some(Element::Section(v) | Element::Elevation(v)) => v.crop.is_some(),
        Some(Element::DetailView(_)) => true,
        Some(Element::DraftingView(v)) => v.crop.is_some(),
        _ => false,
    }
}

/// How far an element reaches: its solids, and what only plans draw of it. It must take all that `render::plan_shows_among` takes
/// of a kind it knows.
#[derive(Default, PartialEq)]
struct Reach {
    solid: Option<[[f64; 3]; 2]>,
    flat: Vec<P2>,
    /// The ends of its model lines, which a plan shows by their heights.
    lines: Vec<[f64; 3]>,
    /// What one plan alone shows of it, each point with that plan.
    alone: Vec<(Guid, P2)>,
}

/// Elements, each with how far it reached before an edit and reaches after it.
type Reaches = Vec<(Id, [Reach; 2])>;

/// How far element `id` of `m` reaches; none where it isn't known.
fn reach(m: &Model, id: Id) -> Option<Reach> {
    let Some(e) = m.elements.get(id) else { return Some(Reach::default()) };
    let solid = || {
        let solids = view3d::solids_of(m, id);
        let [mut lo, mut hi] = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
        for p in solids.iter().flat_map(view3d::Solid::corners) {
            for i in 0..3 {
                (lo[i], hi[i]) = (lo[i].min(p[i]), hi[i].max(p[i]));
            }
        }
        lo.iter().chain(&hi).all(|x| x.is_finite()).then_some([lo, hi])
    };
    let flat = |flat: Vec<P2>| Some(Reach { flat, ..Reach::default() });
    match e {
        // Views, and what stands on sheets: nothing of them is in a drawn view. A drafting view's own things are its own.
        Element::Sheet(_)
        | Element::Schedule(_)
        | Element::PanelSchedule(_)
        | Element::RebarDetail(_)
        | Element::ColumnSchedule(_)
        | Element::View3D(_)
        | Element::DraftingView(_)
        | Element::Circuit(_)
        | Element::ProjectInfo(_) => Some(Reach::default()),
        // But for what the callouts that open the view it places print of it: its number, and its sheet's.
        Element::Viewport(v) => Some(Reach { alone: render::callouts_extent(m, v.view), ..Reach::default() }),
        Element::Text(n) => flat(std::iter::once(n.at).chain(n.leader_points()).collect()),
        Element::Dimension(d) => flat(vec![d.at]),
        Element::Tag(t) => flat(m.tag_points(t)),
        Element::DetailLine(l) => flat(l.curve.points()),
        Element::Room(r) => flat(vec![r.point]),
        Element::RoomSeparator(s) => flat(vec![s.start, s.end]),
        Element::Wall(_) | Element::Floor(_) | Element::Ceiling(_) | Element::Column(_) | Element::StructuralColumn(_) => {
            Some(Reach { solid: Some(solid()?), ..Reach::default() })
        }
        // A plan draws an opening's leaves standing open: no further from it than it is wide.
        Element::Door(_) | Element::Window(_) => {
            let [lo, hi] = solid()?;
            let wide = m.opening_type(e)?.width + (hi[0] - lo[0]).max(hi[1] - lo[1]);
            let mut flat = vec![P2(lo[0] - wide, lo[1] - wide), P2(hi[0] + wide, hi[1] + wide)];
            // An industrial door's equipment.
            flat.extend(m.opening_pieces(e).into_iter().flat_map(|p| p.outline));
            Some(Reach { solid: Some([lo, hi]), flat, ..Reach::default() })
        }
        Element::Component(c) => {
            let mut flat = crate::component_geometry::Components::new(m).outlines(c);
            flat.extend(m.component_marks(c).iter().flat_map(|(mark, ..)| mark.points()));
            // Of every detail level: a view may have any.
            let lines: Vec<_> = m.component_model_lines(c, None, true).into_iter().flat_map(|(ends, _)| ends).collect();
            let solid = solid();
            // One of nothing known of is asked for.
            (solid.is_some() || !lines.is_empty() || !flat.is_empty()).then_some(Reach { solid, flat, lines, alone: Vec::new() })
        }
        _ => None,
    }
}

/// What `r` takes of view `view`, as it lies on its paper; none for nothing.
fn seen(m: &Model, view: Guid, r: &Reach) -> Option<Rect> {
    let corners = |[lo, hi]: [[f64; 3]; 2]| [P2(lo[0], lo[1]), P2(hi[0], lo[1]), P2(hi[0], hi[1]), P2(lo[0], hi[1])];
    if let Some(v) = m.section_geometry(view) {
        let [lo, hi] = r.solid?;
        let u = (v.end - v.start).unit();
        let past = render::GRID_PAST;
        let ends = |p: P2| [P2((p - v.start).dot(u), lo[2] - past), P2((p - v.start).dot(u), hi[2] + past)];
        return round(&corners([lo, hi]).into_iter().flat_map(ends).collect::<Vec<_>>());
    }
    let angle = render::view_angle(m, view);
    let lines = r.lines.iter().map(|p| P2(p[0], p[1]));
    let alone = r.alone.iter().filter(|(plan, _)| *plan == view).map(|(_, p)| *p);
    let points = r.solid.into_iter().flat_map(corners).chain(r.flat.iter().copied()).chain(lines).chain(alone);
    round(&points.map(|p| turn(p, angle)).collect::<Vec<_>>())
}

/// Whether something that took `was` of a view and takes `now` leaves the box `all` round everything there as it is: it stays
/// inside, and still reaches each edge it reached; that only where it is `steady`, seen now if it was then.
fn leaves([lo, hi]: Rect, was: Option<Rect>, now: Option<Rect>, steady: bool) -> bool {
    let past = |r: Rect| [lo.0 - r[0].0, lo.1 - r[0].1, r[1].0 - hi.0, r[1].1 - hi.1];
    let now = now.map(past);
    now.is_none_or(|n| n.iter().all(|past| *past <= EDGE))
        && was.is_none_or(|r| {
            let edges = past(r).into_iter().enumerate().filter(|(_, past)| *past > -NEAR);
            edges.into_iter().all(|(i, _)| steady && now.is_some_and(|n| n[i] >= -EDGE))
        })
}

/// Whether element `id` is seen in view `view` of `m` wherever it was in `before`'s: shown as it was, in the same phases and
/// option, and in a plan at the same heights.
fn steady(before: &Model, m: &Model, view: Guid, id: Id, [was, now]: &[Reach; 2]) -> bool {
    let (Some(a), Some(b)) = (before.elements.get(id), m.elements.get(id)) else { return false };
    let keys = [crate::phasing::CREATED, crate::phasing::DEMOLISHED, crate::phasing::OPTION];
    let heights = |r: &Reach| (r.solid.map(|[lo, hi]| (lo[2], hi[2])), r.lines.iter().map(|p| p[2]).collect::<Vec<_>>());
    Look::of(before, view).shows(id) == Look::of(m, view).shows(id)
        && keys.iter().all(|k| crate::phasing::value(before, a, k) == crate::phasing::value(m, b, k))
        && (m.section_geometry(view).is_some() || heights(was) == heights(now))
}

/// Whether what changed, each element with how far it reached and reaches, leaves view `view` framed by `kept` as it is.
fn stands(before: &Model, m: &Model, view: Guid, kept: Kept, changed: &BTreeSet<Id>, reaches: &Reaches) -> bool {
    let Some(all) = kept.shown else { return false };
    // Where nothing stood, the levels had a stretch of their own.
    let bare = m.section_geometry(view).is_some() && kept.levels.is_none_or(|e| e == crate::model::EMPTY_LEVELS);
    let past = P2(crate::model::LEVEL_PAST, crate::model::LEVEL_PAST);
    !bare
        && reaches.iter().all(|(id, r @ [was, now])| {
            let steady = steady(before, m, view, *id, r);
            // What is only near what changed, and is as it was.
            if steady && was == now && !changed.contains(id) {
                return true;
            }
            let plan = |r: &Reach| r.solid.map(|[lo, hi]| [P2(lo[0], lo[1]) - past, P2(hi[0], hi[1]) + past]);
            leaves(all, seen(before, view, was), seen(m, view, now), steady)
                && kept.levels.is_none_or(|e| leaves(e, plan(was), plan(now), steady))
        })
}

/// Brings the boxes of the drawn views `views` on from `before` to `m`, where what changed can't have moved them, and gives the
/// views it may have moved: those to ask again.
pub(super) fn carry(before: &Model, m: &Model, works: &[Work; 2], views: impl Iterator<Item = Guid>) -> BTreeSet<Guid> {
    let changed = match m.elements.changed_since(&before.elements) {
        Changed::Ids(ids) if before.same_settings(m) => Some(ids),
        _ => None,
    };
    // Levels, plans and scope boxes say how other views are cut and cropped.
    let governs = |id: &Id| {
        [before, m].iter().any(|m| matches!(m.elements.get(*id), Some(Element::Level(_) | Element::PlanView(_) | Element::ScopeBox(_))))
    };
    let ruled = changed.as_ref().is_none_or(|ids| ids.iter().any(governs));
    let known = !ruled;
    let few = changed.as_ref().filter(|ids| known && ids.len() <= MOST);
    // What changed, what stands in or on it and the walls it may join, before and after: made for the first view that asks.
    let mut reaches: Option<Option<Reaches>> = None;
    let reached = |ids: &BTreeSet<Id>| {
        let thickest = m.types.wall.values().map(|t| t.thickness).filter(|t| t.is_finite()).fold(0.0, f64::max);
        // A fascia may end elsewhere for a wall near it.
        if !update::fascias_near(before, m, ids, thickest).is_empty() {
            return None;
        }
        let mut all = ids.clone();
        for m in [before, m] {
            let lookup = m.lookup();
            all.extend(ids.iter().filter_map(|id| m.elements.guid(*id)).flat_map(|g| lookup.referrers(&g).collect::<Vec<_>>()));
            let walls = ids.iter().filter(|id| matches!(m.elements.get(**id), Some(Element::Wall(_))));
            let boxes: Vec<_> =
                walls.filter_map(|id| reach(m, *id)?.solid).map(|[lo, hi]| ([lo[0], lo[1], hi[0], hi[1]], lo[2], hi[2])).collect();
            if !boxes.is_empty() {
                all.extend(lookup.walls_near_at(&boxes, thickest + update::REACH));
            }
        }
        if all.len() > MOST {
            return None;
        }
        all.into_iter().map(|id| Some((id, [reach(before, id)?, reach(m, id)?]))).collect()
    };
    // The drafting views and plans what changed is drawn in alone.
    let own: BTreeSet<Guid> = changed
        .iter()
        .flatten()
        .flat_map(|id| [before, m].map(|m| m.elements.get(*id).into_iter().flat_map(|e| view_of(m, e)).collect::<Vec<_>>()))
        .flatten()
        .collect();
    let mut again = BTreeSet::new();
    let mut on: BTreeMap<Guid, Kept> = BTreeMap::new();
    for view in views {
        let same = match (before.elements.get(view), m.elements.get(view)) {
            (Some(a), Some(b)) => a == b,
            _ => false,
        };
        let stays = same
            && match m.elements.get(view) {
                Some(Element::DraftingView(v)) => v.crop.is_some() || (known && !own.contains(&view)),
                Some(Element::DetailView(_)) => known,
                _ if known && cropped(m, view) => true,
                _ => few.is_some_and(|ids| {
                    let Some(reaches) = reaches.get_or_insert_with(|| reached(ids)) else { return false };
                    kept(before, &works[0], view).is_some_and(|kept| stands(before, m, view, kept, ids, reaches))
                }),
            };
        if !stays {
            again.insert(view);
        } else if let Some(kept) = before.derived.view_box_kept(before, view) {
            // Its twin, which tests hold it to: the view asked again.
            #[cfg(any(test, debug_assertions))]
            if cfg!(test) || HELD.load(std::sync::atomic::Ordering::Relaxed) {
                assert_eq!(Some(kept), ask(m, &works[1], view), "what changed moved the box of view {view:?}");
            }
            on.insert(view, kept);
        }
    }
    m.derived.keep_view_boxes(m, on);
    again
}

/// The view `e` is drawn in alone, if it is.
fn view_of(m: &Model, e: &Element) -> Option<Guid> {
    match e {
        Element::DetailLine(l) => Some(l.view),
        Element::FilledRegion(r) => Some(r.view),
        Element::Text(n) => Some(n.view),
        Element::Annotation(a) => Some(a.view),
        Element::Table(t) => Some(t.view),
        Element::GraphicLegend(g) => Some(g.view),
        Element::Dimension(d) => d.view,
        Element::RepeatingDetail(r) => Some(r.view),
        Element::DetailGroup(g) => Some(g.view),
        _ => m.annotation_plan(e).map(|id| m.guid(id)),
    }
}
