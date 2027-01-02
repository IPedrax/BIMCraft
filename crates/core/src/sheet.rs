//! Sheets: paper with an optional title block, and views placed on it at a scale. A sheet is drawn once,
//! at [`DENSITY`] px per paper mm, as a display list in paper pixels: what the PNG, the PDF and the
//! desktop's sheet view show. Each view on it is drawn as its own view draws it, moved onto the
//! paper and made the viewport's to pick, and titled under it; a section's picture of what lies
//! beyond, and the 3D view's, go in as images. A schedule is a ruled table under its title, the
//! size its lettering makes it. Text notes go on the paper itself.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;

use bimcraft_i18n::msg;

use crate::geom::P2;
use crate::graphics::{self, Look};
use crate::headings::HeadingFamily;
use crate::ids::Changed;
use crate::language::Language;
use crate::model::{Element, Guid, Id, Key, Model, Schedule, TitleAlign, Viewport};
use crate::pen::Pen;
use crate::render::revision_clouds;
use crate::render::{self, Drawing, PAPER, Part, Prim, Rgb, View};
use crate::text::TextType;
use crate::viewport::TitleSource;
use crate::{font, schedule, table, view3d};

mod aside;
mod columns;
pub(crate) mod detail;
pub mod kept;
mod panel;
pub mod placing;
pub mod split;

/// Paper px per mm in a sheet's drawing: plan lettering 10 px tall comes out 2 mm on paper.
pub const DENSITY: f64 = 5.0;
/// Room around what a view shows, on paper, for grid bubbles and the like: mm.
const ROOM: f64 = 12.0;
const INK: Rgb = Rgb(25, 25, 25);
/// A schedule's lettering and its title's, px: 2.5 mm and 3.5 mm on paper.
const CELL_TEXT: f32 = 12.5;
const TITLE_TEXT: f32 = 17.5;
/// A schedule's rows and its title's, and the room either side of a cell's text, px.
const ROW: f32 = 30.0;
const TITLE_ROW: f32 = 45.0;
const PAD: f32 = 10.0;

/// Paper mm (from the bottom left corner, y up) to the sheet drawing's pixels.
fn page(paper: P2) -> View {
    View {
        angle: 0.0,
        scale: DENSITY,
        cx: paper.0 / 2.0,
        cy: paper.1 / 2.0,
        width: (paper.0 * DENSITY).round() as u32,
        height: (paper.1 * DENSITY).round() as u32,
    }
}

/// View `view` at 1 : `scale` on paper: the frame its drawing gets, `ROOM` mm around what it shows
/// (a 3D view's picture, as large as the model comes out); a schedule's, its table's.
pub(crate) fn framing(m: &Model, view: impl Key, scale: f64) -> Option<View> {
    framing_in(m, &Work::new(), view, scale, None)
}

/// What a sheet's sections and elevations ask of the whole model, made once a sheet for all whose phases leave out the same
/// elements, when the first of them asks.
#[derive(Default)]
struct Work(std::cell::RefCell<Vec<std::rc::Rc<render::SectionWork>>>);

impl Work {
    fn new() -> Self {
        Self::default()
    }

    /// The work section or elevation `view` of `m` is drawn from.
    fn of(&self, m: &Model, view: impl Key) -> std::rc::Rc<render::SectionWork> {
        let kept = self.0.borrow().iter().find(|w| w.serves(m, view)).cloned();
        kept.unwrap_or_else(|| {
            let made = std::rc::Rc::new(render::SectionWork::new_for_view(m, view));
            self.0.borrow_mut().push(std::rc::Rc::clone(&made));
            made
        })
    }
}

/// [`framing`], a section's of `work`, a schedule's as sheet `on` has it.
fn framing_in(m: &Model, work: &Work, view: impl Key, scale: f64, on: Option<Id>) -> Option<View> {
    let k = DENSITY / scale;
    let view = m.guid(view);
    let angle = render::view_angle(m, view);
    match m.elements.get(view)? {
        Element::Schedule(sc) => {
            let (width, height) = match &sc.graphic {
                Some(g) => {
                    let (w, h) = crate::table::size(m, &g.table(m));
                    ((w * DENSITY).ceil() as u32, (h * DENSITY).ceil() as u32)
                }
                None => table_size(&table_of(m, m.elements.id(view), sc, on)),
            };
            return Some(View { angle: 0.0, scale: 1.0, cx: 0.0, cy: 0.0, width, height });
        }
        Element::PanelSchedule(ps) => {
            let (width, height) = panel::size(m, ps)?;
            return Some(View { angle: 0.0, scale: 1.0, cx: 0.0, cy: 0.0, width, height });
        }
        // A rebar detail draws its own picture, at the scale it is placed at.
        Element::RebarDetail(rd) => {
            let (width, height) = detail::size(m, rd, k)?;
            return Some(View { angle: 0.0, scale: k, cx: 0.0, cy: 0.0, width, height });
        }
        Element::ColumnSchedule(cs) => {
            let (width, height) = columns::size(m, cs, k)?;
            return Some(View { angle: 0.0, scale: k, cx: 0.0, cy: 0.0, width, height });
        }
        Element::View3D(v) => {
            let cam = revision_view_camera(m, view, v, k, &Look::of(m, view));
            return Some(View { angle: 0.0, scale: k, cx: 0.0, cy: 0.0, width: cam.width, height: cam.height });
        }
        _ => {}
    }
    // A cropped section, or a detail of one, seen along its own line, takes its crop, whatever the model has in it.
    let shown = match render::section_crop_on_paper(m, view, k) {
        Some(crop) => Some(crop),
        None => {
            let shown = revision_clouds::fit_around(m, view, angle, kept::shown(m, work, view)?);
            let heads = m.section_geometry(view).map(|_| render::HeadRoom::of(m, view));
            shown.map(|bare| heads.map_or(bare, |h| h.round(bare, 1.0 / k)))
        }
    };
    let [lo, hi] = shown.unwrap_or([P2(-5000.0, -5000.0), P2(5000.0, 5000.0)]);
    let side = |d: f64| ((d * k + 2.0 * ROOM * DENSITY).ceil().clamp(1.0, f64::from(u32::MAX))) as u32;
    let c = turn(P2((lo.0 + hi.0) / 2.0, (lo.1 + hi.1) / 2.0), -angle);
    Some(View { angle, scale: k, cx: c.0, cy: c.1, width: side(hi.0 - lo.0), height: side(hi.1 - lo.1) })
}

/// The box of its frame `view`, px, that section, elevation, detail of one or drafting view `id` is cropped to, out to whole
/// pixels: what its paper lies under and what it paints its picture over, so a cropped view hides nothing beside it and is picked
/// over its crop alone. None for a view not cropped, or another.
fn crop_box(m: &Model, id: impl Key, view: &View) -> Option<[(f32, f32); 2]> {
    let id = m.guid(id);
    let [lo, hi] = match m.elements.get(id)? {
        Element::DraftingView(v) => v.crop?,
        _ => {
            let v = m.section_geometry(id)?;
            let [bottom, top] = v.crop?;
            [P2(0.0, bottom), P2(v.start.dist(v.end), top)]
        }
    };
    let (a, b) = (view.px(P2(lo.0, hi.1)), view.px(P2(hi.0, lo.1)));
    let (w, h) = (view.width as f32, view.height as f32);
    Some([(a.0.floor().clamp(0.0, w), a.1.floor().clamp(0.0, h)), (b.0.ceil().clamp(0.0, w), b.1.ceil().clamp(0.0, h))])
}

/// The picture under view `id`'s lines, put at `(ox, oy)` of `d`: no more of it than the view's crop.
fn picture_into(d: &mut Drawing, m: &Model, id: impl Key, view: &View, img: view3d::Image, (ox, oy): (f32, f32)) {
    let picture = Prim::Image { at: (0.0, 0.0), width: img.width, height: img.height, rgba: img.rgba, ink: false, angle: 0.0, full: None };
    let pieces = match crop_box(m, id, view) {
        Some([lo, hi]) => picture.cropped(lo, hi),
        None => vec![picture],
    };
    for p in pieces {
        d.push(p.moved(ox, oy));
    }
}

/// What `margins` round view `view`'s crop region (left, bottom, right, top, mm on paper at the view's own scale) take of the paper
/// past its frame at 1 : `scale`, mm: the frame itself leaves some room round the crop region.
fn past_frame(m: &Model, view: impl Key, scale: f64, margins: [f64; 4]) -> [f64; 4] {
    let view = m.guid(view);
    // A section's frame leaves room for its datums over and under its crop region.
    let datums = render::grids_past(m, view) / scale;
    let [left, bottom, right, top] = margins.map(|v| v * graphics::scale_of(m, view) / scale);
    [left - ROOM, bottom - ROOM - datums, right - ROOM, top - ROOM - datums].map(|v| v.max(0.0))
}

/// The room a piece of annotation is given past the point it was placed by, where no margin says how far it may go, mm on paper.
const PIECE: f64 = 10.0;
/// The most a side takes for annotation with the annotation crop off, mm on paper: what stands farther out is a stray, which
/// neither takes the view's title away from it nor makes an exported picture mostly empty.
const OFF_MOST: f64 = 100.0;

/// The margins view `view`'s annotation stands in, mm on paper at its own scale. With its annotation crop on, a margin with
/// something in it whole and an empty one not at all, so that an empty one neither keeps a view off a sheet it fits nor moves its
/// title. Turned off, as far as its annotation reaches. Never set, a section's as before there was one: none.
fn stood_in(m: &Model, view: impl Key) -> [f64; 4] {
    let view = m.guid(view);
    let Some(a) = crate::annotation_crop::of(m, view) else { return [0.0; 4] };
    if (a.on && a.margins() == [0.0; 4]) || (!a.on && crate::annotation_crop::held(m, view).is_none()) {
        return [0.0; 4];
    }
    let (margins, n) = (a.margins(), graphics::scale_of(m, view));
    let reach = crate::annotation_crop::reach(m, view, if a.on { f64::INFINITY } else { (OFF_MOST - PIECE) * n });
    std::array::from_fn(|k| match reach[k] {
        far if far <= 0.0 => 0.0,
        _ if a.on => margins[k],
        far => far / n + PIECE,
    })
}

/// The paper round its frame view `view` takes at 1 : `scale`, for the annotation that stands there.
fn past_used(m: &Model, view: impl Key, scale: f64) -> [f64; 4] {
    let view = m.guid(view);
    past_frame(m, view, scale, stood_in(m, view))
}

/// [`framing`] of a view on paper of its own, which has nothing round it for its annotation to run onto: grown by what its
/// annotation crop keeps past its frame or, with that off, by how far its annotation reaches.
pub(crate) fn framing_alone(m: &Model, view: impl Key, scale: f64) -> Option<View> {
    let view = m.guid(view);
    let v = framing(m, view, scale)?;
    let margins = match crate::annotation_crop::of(m, view).filter(|a| a.on) {
        Some(a) if crate::annotation_crop::region(m, view).is_some() => a.margins(),
        _ => stood_in(m, view),
    };
    let [left, bottom, right, top] = past_frame(m, view, scale, margins).map(|x| x * DENSITY);
    if [left, bottom, right, top] == [0.0; 4] {
        return Some(v);
    }
    let middle = v.px(P2(v.cx, v.cy));
    let c = v.mm((middle.0 + ((right - left) / 2.0) as f32, middle.1 + ((bottom - top) / 2.0) as f32));
    let side = |now: u32, more: f64| (f64::from(now) + more).ceil().clamp(1.0, f64::from(u32::MAX)) as u32;
    Some(View { cx: c.0, cy: c.1, width: side(v.width, left + right), height: side(v.height, bottom + top), ..v })
}

/// `p` turned `angle` degrees counter-clockwise about the origin.
fn turn(p: P2, angle: f64) -> P2 {
    let (sin, cos) = angle.to_radians().sin_cos();
    P2(p.0 * cos - p.1 * sin, p.0 * sin + p.1 * cos)
}

/// How much paper view `view` takes at 1 : `scale`, mm.
pub fn size(m: &Model, view: impl Key, scale: f64) -> Option<P2> {
    size_on(m, None, view, scale)
}

/// [`size`] on sheet `on`: a schedule that lists only what the sheet's plans show is as long as it is there.
pub fn size_on(m: &Model, on: Option<Id>, view: impl Key, scale: f64) -> Option<P2> {
    framing_in(m, &Work::new(), view, scale, on).map(|v| P2(f64::from(v.width) / DENSITY, f64::from(v.height) / DENSITY))
}

/// What viewport `vp` shows, framed: a schedule it splits, as its blocks stand ([`split`]).
fn framing_of(m: &Model, work: &Work, vp: &Viewport) -> Option<View> {
    match split::size(m, vp) {
        Some((width, height)) => Some(View { angle: 0.0, scale: 1.0, cx: 0.0, cy: 0.0, width, height }),
        None => framing_in(m, work, vp.view, vp.scale, m.elements.id(vp.sheet)),
    }
}

/// How much paper viewport `vp` takes, mm, unturned and without its title.
pub fn viewport_size(m: &Model, vp: &Viewport) -> Option<P2> {
    framing_of(m, &Work::new(), vp).map(|v| P2(f64::from(v.width) / DENSITY, f64::from(v.height) / DENSITY))
}

/// How much paper schedule `sc` takes, mm: its own table's size, for one not yet in the model (a
/// built-in schedule dragged onto a sheet before it becomes the project's), as sheet `on` has it.
pub fn schedule_size(m: &Model, sc: &Schedule, on: Option<Id>) -> P2 {
    let (width, height) = table_size(&table_of(m, None, sc, on));
    P2(f64::from(width) / DENSITY, f64::from(height) / DENSITY)
}

/// The title block on sheet `sheet`, mm on its paper: its least and greatest corners, round what it draws; none where the
/// sheet has none.
pub fn title_frame(m: &Model, sheet: impl Key) -> Option<[P2; 2]> {
    let (_, a) = m.title_block_on(sheet)?;
    let f = m.families.get(&a.family)?;
    let values = crate::family::title_block::values_on(m, a, f).ok()?;
    crate::family::annotation::bounds(m, f, &values).ok().flatten()
}

/// The ends and corners of the lines of the title block on sheet `sheet`, on paper in mm: what a dragged schedule's corner
/// snaps to, as Revit's snaps to a title block's lines. None for a sheet without one.
pub fn title_corners(m: &Model, sheet: impl Key) -> Vec<P2> {
    let Some((_, a)) = m.title_block_on(sheet) else { return Vec::new() };
    let Some(f) = m.families.get(&a.family) else { return Vec::new() };
    let Ok(values) = crate::family::title_block::values_on(m, a, f) else { return Vec::new() };
    let Ok(marks) = crate::family::annotation::marks(f, &values) else { return Vec::new() };
    let mut out: Vec<P2> = Vec::new();
    for mark in marks {
        if let crate::family::annotation::PaperMark::Line { pts, .. } = mark {
            for p in pts {
                if !out.iter().any(|q| (q.0 - p.0).abs() < 1e-6 && (q.1 - p.1).abs() < 1e-6) {
                    out.push(p);
                }
            }
        }
    }
    out
}

/// Whether any viewport of `view` takes its view's scale and hasn't `scale` yet: what `scale` asks before it
/// changes the model, so a scale a view already has leaves it as it was, with no undo step of its own.
pub fn follows_scale(m: &Model, view: impl Key, scale: f64) -> bool {
    let view = m.guid(view);
    m.elements.values().any(|e| matches!(e, Element::Viewport(vp) if vp.view == view && vp.follow_scale && vp.scale != scale))
}

/// Every viewport of `view` that takes its view's scale takes `scale`: a viewport placed at its view's own scale
/// follows it as it changes, as it does in Revit, and one placed at a scale of its own keeps that one.
pub fn follow_scale(m: &mut Model, view: impl Key, scale: f64) {
    let view = m.guid(view);
    // Only those that differ, so a command that changes nothing leaves the model as it was.
    let placed: Vec<Id> = m
        .elements
        .iter()
        .filter(|(_, e)| matches!(e, Element::Viewport(vp) if vp.view == view && vp.follow_scale && vp.scale != scale))
        .map(|(id, _)| *id)
        .collect();
    for id in placed {
        if let Some(Element::Viewport(vp)) = m.elements.get_mut(id) {
            vp.scale = scale;
        }
    }
}

/// The sections and elevations (and their callouts) on sheets, each once, with the viewports each is on.
fn placed_sections(m: &Model) -> BTreeMap<Guid, Vec<Id>> {
    let mut out: BTreeMap<Guid, Vec<Id>> = BTreeMap::new();
    for id in m.lookup().rare("viewport") {
        if let Some(Element::Viewport(vp)) = m.elements.get(id)
            && m.section_geometry(vp.view).is_some()
        {
            out.entry(vp.view).or_default().push(id);
        }
    }
    out
}

/// The sections and elevations on sheets whose level heads may take another room in `m` than in `before`: every one when a
/// level, a level type, a family that draws a head or the units changed, else those that changed themselves.
fn reheaded(before: &Model, m: &Model) -> BTreeMap<Guid, Vec<Id>> {
    fn drawn_by(m: &Model) -> impl Iterator<Item = Option<&crate::family::Family>> {
        m.level_types.values().map(|t| m.heading_family(&t.heading))
    }
    let mut views: Option<BTreeSet<Guid>> = Some(BTreeSet::new());
    match m.elements.changed_since(&before.elements) {
        Changed::Ids(ids) => {
            for id in ids {
                for e in [before.elements.get(id), m.elements.get(id)].into_iter().flatten() {
                    match e {
                        Element::Level(_) => views = None,
                        Element::Section(_) | Element::Elevation(_) | Element::DetailView(_) => {
                            if let Some(views) = &mut views {
                                views.insert(m.guid(id));
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        Changed::All => views = None,
    }
    if views.is_some() && (before.level_types != m.level_types || before.units != m.units || drawn_by(before).ne(drawn_by(m))) {
        views = None;
    }
    if views.as_ref().is_some_and(BTreeSet::is_empty) {
        return BTreeMap::new();
    }
    let mut placed = placed_sections(m);
    placed.retain(|view, _| views.as_ref().is_none_or(|v| v.contains(view)));
    placed
}

/// The drawn views on sheets whose frames what changed since `before` may have moved, each with the viewports it is on.
fn reframed(before: &Model, m: &Model, works: &[Work; 2]) -> BTreeMap<Guid, Vec<Id>> {
    let mut placed: BTreeMap<Guid, Vec<Id>> = BTreeMap::new();
    for id in m.lookup().rare("viewport") {
        if let Some(Element::Viewport(vp)) = m.elements.get(id)
            && let Some(
                Element::Level(_)
                | Element::PlanView(_)
                | Element::DetailView(_)
                | Element::Section(_)
                | Element::Elevation(_)
                | Element::DraftingView(_),
            ) = m.elements.get(vp.view)
        {
            placed.entry(vp.view).or_default().push(id);
        }
    }
    if placed.is_empty() {
        return placed;
    }
    let again = kept::carry(before, m, works, placed.keys().copied());
    placed.retain(|view, _| again.contains(view));
    placed
}

/// How far the middle of view `view`'s frame moved over what the view draws between `before` and `m`, mm of the model as it lies
/// on the paper. None where there is nothing to compare: a view new, turned, or looking another way.
fn middle_moved(before: &Model, m: &Model, works: &[Work; 2], view: Guid, scale: f64) -> Option<P2> {
    let was = framing_in(before, &works[0], view, scale, None)?;
    let now = framing_in(m, &works[1], view, scale, None)?;
    if was.angle != now.angle {
        return None;
    }
    let mut by = P2(now.cx - was.cx, now.cy - was.cy);
    // A section is measured along its own line, from where that starts.
    match (before.section_geometry(view), m.section_geometry(view)) {
        (Some(a), Some(b)) => {
            let (u, v) = ((a.end - a.start).unit(), (b.end - b.start).unit());
            if u.dist(v) > 1e-9 || a.looking().dist(b.looking()) > 1e-9 {
                return None;
            }
            by = by + P2((b.start - a.start).dot(u), 0.0);
        }
        (None, None) => {}
        _ => return None,
    }
    Some(turn(by, now.angle))
}

/// The placed schedules that came out wider or longer than they were in `before`, or smaller, each with how far its viewport's
/// middle goes for its top left corner to stay, mm of paper: a list grows down and to the right, as it is read. Laying a long
/// schedule out takes time, so only those that list a kind of element the edit changed are measured.
fn regrown(before: &Model, m: &Model) -> Vec<(Id, P2)> {
    let kinds: Option<BTreeSet<&str>> = match m.elements.changed_since(&before.elements) {
        Changed::Ids(ids) if before.same_settings(m) => {
            Some(ids.iter().flat_map(|id| [before, m].map(|m| m.elements.get(*id).map(Element::category))).flatten().collect())
        }
        _ => None,
    };
    let listed = |id: Id| {
        let (Element::Viewport(was), Element::Viewport(vp)) = (before.elements.get(id)?, m.elements.get(id)?) else { return None };
        let (Element::Schedule(old), Element::Schedule(sc)) = (before.elements.get(vp.view)?, m.elements.get(vp.view)?) else {
            return None;
        };
        if was != vp || sc.is_graphic() || old.is_graphic() {
            return None;
        }
        let same = old == sc && kinds.as_ref().is_some_and(|k| !k.iter().any(|kind| sc.lists(kind)));
        if same {
            return None;
        }
        let grown = viewport_size(m, vp)? - viewport_size(before, was)?;
        (grown != P2(0.0, 0.0)).then(|| (id, turn(P2(grown.0 / 2.0, -grown.1 / 2.0), vp.angle)))
    };
    m.lookup().rare("viewport").filter_map(listed).collect()
}

/// The viewports to move, each with its new `at` and `title_offset`, for what is drawn to stay where it stood on its sheets in
/// `before`. A viewport stands by the middle of its frame, so a frame that grows or shrinks at one side (a wall drawn past the
/// plan's edge, a crop dragged) would slide everything in it: the viewport moves by as much the other way. Its title hangs from
/// the frame's corner still, and so makes way for what is drawn there. Level heads that take another room (another type, a
/// rename, a level deleted, a head turned on or jogged) are the exception: the title too stays, moved back by what they took.
/// One placed or changed since `before` stays where it was put.
pub(crate) fn keep_still(before: &Model, m: &Model) -> Vec<(Id, P2, P2)> {
    let mut moved: BTreeMap<Id, (P2, P2)> = BTreeMap::new();
    // Views that say nothing of their levels have the same room at the same scale.
    let mut plain: [BTreeMap<u64, render::HeadRoom>; 2] = Default::default();
    let works: [Work; 2] = Default::default();
    // The viewports of a view that neither came nor changed with it.
    let kept = |id: Id| match (before.elements.get(id), m.elements.get(id)) {
        (Some(Element::Viewport(a)), Some(Element::Viewport(b))) if a == b => Some(b),
        _ => None,
    };
    let on_paper = |vp: &Viewport, by: P2| turn(by * (1.0 / vp.scale), vp.angle);
    for (view, viewports) in reframed(before, m, &works) {
        for id in viewports {
            let Some(vp) = kept(id) else { continue };
            if let Some(by) = middle_moved(before, m, &works, view, vp.scale).filter(|by| by.dist(P2(0.0, 0.0)) > 1e-6) {
                moved.insert(id, (on_paper(vp, by), P2(0.0, 0.0)));
            }
        }
    }
    for (view, viewports) in reheaded(before, m) {
        if before.section_geometry(view).is_none() {
            continue;
        }
        // A cropped view stands by the middle of its crop, whatever heads it shows; cropped or uncropped, it is placed anew.
        let crop = |m: &Model| m.section_geometry(view).and_then(|v| v.crop);
        let cropped = crop(m).is_some();
        if crop(before).is_some() != cropped {
            continue;
        }
        let mut room = |i: usize, m: &Model| {
            if cropped {
                render::HeadRoom::in_crop(m, view)
            } else if m.elements.get(view).and_then(crate::level_heads::of_element).is_some_and(|h| h.is_empty()) {
                let scale = graphics::scale_of(m, view).to_bits();
                plain[i].entry(scale).or_insert_with(|| render::HeadRoom::of(m, view)).clone()
            } else {
                render::HeadRoom::of(m, view)
            }
        };
        let rooms = [room(0, before), room(1, m)];
        if rooms[0] == rooms[1] {
            continue;
        }
        // Only a jog reaches past the view's heights, and only then is it worth the model's solids to find them.
        let bare = |i: usize, m: &Model| {
            let (lo, hi) =
                if rooms[i].jogs() { render::section_span_heights(m, &works[i].of(m, view), view).unwrap_or_default() } else { (0.0, 0.0) };
            [P2(0.0, lo), P2(0.0, hi)]
        };
        let bare = [bare(0, before), bare(1, m)];
        for id in viewports {
            let Some(vp) = kept(id) else { continue };
            // How far the room goes out past the bare box, mm of the model.
            let past = |i: usize| {
                let [lo, hi] = rooms[i].round(bare[i], vp.scale / DENSITY);
                [lo - bare[i][0], hi - bare[i][1]]
            };
            let (was, now) = (past(0), past(1));
            // As much room at both sides of a crop: the drawing stays by itself, and only a jog takes the title down.
            let (was, now) = if cropped {
                let out = |i: usize| rooms[i].evened(vp.scale / DENSITY, bare[i]);
                let (was, now) = (out(0), out(1));
                ([was * -1.0, was], [now * -1.0, now])
            } else {
                (was, now)
            };
            let by = on_paper(vp, (now[0] + now[1] - was[0] - was[1]) * 0.5);
            let grown = (now[1] - now[0] - (was[1] - was[0])) * (0.5 / vp.scale);
            let (sin, cos) = crate::render::sin_cos_degrees(vp.angle);
            let (sin, cos) = (f64::from(sin).abs(), f64::from(cos).abs());
            // How far the turned frame's left and bottom go out from its middle.
            // A cropped view's title starts at its crop, not at the room beside it (`title_plan`).
            let across = if cropped { 0.0 } else { grown.0 };
            let out = P2(across * cos + grown.1 * sin, grown.0 * sin + grown.1 * cos);
            // The whole frame's move has the heads' in it.
            moved.entry(id).or_insert((by, P2(0.0, 0.0))).1 = out - by;
        }
    }
    moved.extend(regrown(before, m).into_iter().map(|(id, by)| (id, (by, P2(0.0, 0.0)))));
    let to = |(id, (by, title)): (Id, (P2, P2))| {
        let vp = kept(id)?;
        let to = (crate::commands::micron(vp.at + by), crate::commands::micron(vp.title_offset + title));
        (to != (vp.at, vp.title_offset)).then_some((id, to.0, to.1))
    };
    moved.into_iter().filter_map(to).collect()
}

/// Puts each viewport of `still` ([`keep_still`]) where it goes, with its title; the moves made.
pub(crate) fn stand(m: &mut Model, still: Vec<(Id, P2, P2)>) -> Along {
    let mut along = Along::default();
    let was = m.elements.state();
    for (id, at, title) in still {
        if let Some(Element::Viewport(vp)) = m.elements.get_mut(id) {
            along.0.insert(id, Some([(vp.at, vp.title_offset), (at, title)]));
            (vp.at, vp.title_offset) = (at, title);
        }
    }
    m.derived.view_boxes_stand(was, &m.elements);
    along
}

/// Where a viewport stands: its `at` and its `title_offset`.
type Stand = (P2, P2);

/// The viewports [`stand`] moved, each from where to where: nobody's edit, so two people whose edits move the same view along
/// are not in each other's way. None for one that was also moved some other way in between, by hand.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Along(BTreeMap<Id, Option<[Stand; 2]>>);

impl Along {
    /// These moves, then `more`.
    pub(crate) fn then(&mut self, more: &Along) {
        for (id, new) in &more.0 {
            let whole = match self.0.get(id) {
                None => *new,
                Some(old) => old.zip(*new).filter(|([_, a], [b, _])| a == b).map(|([from, _], [_, to])| [from, to]),
            };
            self.0.insert(*id, whole);
        }
    }

    /// Whether these moves are all that `id` changed by from `before` to `after`.
    pub(crate) fn only(&self, before: &Model, after: &Model, id: Id) -> bool {
        let Some(Some([from, to])) = self.0.get(&id) else { return false };
        let (Some(was), Some(is)) = (before.elements.get(id), after.elements.get(id)) else { return false };
        let stands = |e: &Element, s: &Stand| matches!(e, Element::Viewport(vp) if (vp.at, vp.title_offset) == *s);
        stands(was, from) && stands(is, to) && crate::revisions::stands_elsewhere(was, is)
    }

    /// The moves of the viewports `ids` between `before` and `after`.
    pub(crate) fn between(before: &Model, after: &Model, ids: impl IntoIterator<Item = Id>) -> Along {
        let stand = |m: &Model, id: Id| match m.elements.get(id) {
            Some(Element::Viewport(vp)) => Some((vp.at, vp.title_offset)),
            _ => None,
        };
        Along(ids.into_iter().filter_map(|id| Some((id, Some([stand(before, id)?, stand(after, id)?])))).collect())
    }

    /// The viewports moved.
    pub(crate) fn ids(&self) -> impl Iterator<Item = Id> + '_ {
        self.0.keys().copied()
    }
}

/// A placed view's scale when none is given: its own, or, for an unscaled 3D view, the finest
/// offered project scale from the default up at which [`spot`] finds it and its title a place in the
/// sheet's room, clear of the views there and the title block (or in the title block's drawing
/// area). If none fits, use the coarsest offered scale. Assigned view and template scales are kept.
pub fn default_scale(m: &Model, sheet: impl Key, view: impl Key, angle: f64, title: &TitleStyle) -> f64 {
    let own = graphics::scale_of(m, view);
    let assigned = graphics::graphics_of(m, view).is_some_and(|g| g.resolved(m).scale.is_some());
    if assigned || !matches!(m.elements.get(view), Some(Element::View3D(_))) {
        return own;
    }
    let sheet = m.guid(sheet);
    let mut scales: Vec<f64> = m.units.scales().iter().copied().filter(|n| *n >= own).collect();
    scales.sort_by(f64::total_cmp);
    scales
        .iter()
        .copied()
        .find(|n| free_spot(m, sheet, view, *n, angle, None, title).is_some())
        .or_else(|| scales.last().copied())
        .unwrap_or(own)
}

/// Viewport `id`'s view frame, and where that frame's top left corner sits in its sheet's drawing,
/// px: a point `p` of the view is at `frame.px(p)` plus that corner.
pub fn frame(m: &Model, id: impl Key) -> Option<(View, (f32, f32))> {
    frame_in(m, &Work::new(), id)
}

/// A view, a schedule or a table as it stands on its sheet, which [`draw`] lists in its drawing: what a front end draws a
/// border round where it is under the pointer or selected.
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    /// The viewport or the table.
    pub id: Id,
    /// Its corners on the paper, mm, turned as it is ([`corners`]): top left, top right, bottom right, bottom left.
    pub corners: [P2; 4],
    /// A view's title's box on the paper, mm ([`title_bounds`]); none for what has no title, or a hidden one.
    pub title: Option<[P2; 2]>,
}

/// Viewport `id`'s four corners on its paper, mm, turned about its `at` as it is: top left, top right,
/// bottom right, bottom left of the plain frame, with the annotation its margins keep past it. None when it isn't a viewport or its view can't be framed.
pub fn corners(m: &Model, id: impl Key) -> Option<[P2; 4]> {
    let Some(Element::Viewport(vp)) = m.elements.get(id) else { return None };
    let size = viewport_size(m, vp)?;
    Some(corners_of(m, vp, size))
}

/// [`corners`] of viewport `vp`, whose view takes `size` of the paper, mm.
fn corners_of(m: &Model, vp: &Viewport, P2(w, h): P2) -> [P2; 4] {
    let (sin, cos) = crate::render::sin_cos_degrees(vp.angle);
    let (sin, cos) = (f64::from(sin), f64::from(cos));
    let at = |(x, y): (f64, f64)| P2(vp.at.0 + x * cos - y * sin, vp.at.1 + x * sin + y * cos);
    let [left, bottom, right, top] = past_used(m, vp.view, vp.scale);
    let (west, south, east, north) = (-w / 2.0 - left, -h / 2.0 - bottom, w / 2.0 + right, h / 2.0 + top);
    [at((west, north)), at((east, north)), at((east, south)), at((west, south))]
}

/// [`frame`], a section's of `work`.
fn frame_in(m: &Model, work: &Work, id: impl Key) -> Option<(View, (f32, f32))> {
    let Some(Element::Viewport(vp)) = m.elements.get(id) else { return None };
    let view = framing_of(m, work, vp)?;
    let (x, y) = page(m.sheet_paper(vp.sheet)?).px(vp.at);
    Some((view, (x - view.width as f32 / 2.0, y - view.height as f32 / 2.0)))
}

/// Clearance between automatically placed views and the title block, mm.
const GAP: f64 = 10.0;

/// How a viewport's title is set: whether its standard title shows, whether its automatic scale line and its rule show,
/// how far it moves from its base place, its margin from the frame, how much wider than the name its rule is, where the
/// name sits on the rule and the text type (none for the built-in single-stroke lettering); or an annotation family as
/// the title, with its type, offset and parameter links.
#[derive(Clone, Debug, PartialEq)]
pub struct TitleStyle {
    pub source: TitleSource,
    pub family: Option<HeadingFamily>,
    pub visible: bool,
    pub scale_visible: bool,
    pub rule_visible: bool,
    pub rule_extra: f64,
    pub alignment: TitleAlign,
    pub offset: P2,
    pub margin: f64,
    pub format: Option<TextType>,
    /// What the standard title says, with `{Parameter}` fields filled from the view.
    pub text: String,
}

impl Default for TitleStyle {
    fn default() -> TitleStyle {
        TitleStyle {
            source: TitleSource::Standard,
            family: None,
            visible: true,
            scale_visible: true,
            rule_visible: true,
            rule_extra: crate::model::TITLE_RULE_EXTRA,
            alignment: TitleAlign::Left,
            offset: P2(0.0, 0.0),
            margin: crate::model::TITLE_MARGIN,
            format: None,
            text: crate::model::DEFAULT_TITLE_TEXT.into(),
        }
    }
}

impl TitleStyle {
    /// The title settings a viewport has: styling from its viewport type, position offset from the viewport itself.
    pub fn of(m: &Model, vp: &Viewport) -> TitleStyle {
        let t = m.viewport_types.get(&vp.type_name).cloned().unwrap_or_default();
        TitleStyle {
            source: t.title_source,
            family: t.title_family.clone(),
            visible: t.title_visible,
            scale_visible: t.title_scale_visible,
            rule_visible: t.title_rule_visible,
            rule_extra: t.title_rule_extra,
            alignment: t.title_alignment,
            offset: vp.title_offset,
            margin: t.title_margin,
            format: t.title_format.clone(),
            text: t.title_text.clone(),
        }
    }
}

fn title_number(x: f64) -> String {
    if x.fract() == 0.0 {
        format!("{}", x as i64)
    } else {
        let mut s = format!("{x}");
        if s.contains('.') && !s.contains('e') {
            while s.ends_with('0') {
                s.pop();
            }
            if s.ends_with('.') {
                s.pop();
            }
        }
        s
    }
}

fn title_parameter_value(m: &Model, kind: crate::model::ParameterKind, v: &serde_json::Value) -> String {
    use crate::model::ParameterKind;
    match kind {
        ParameterKind::Text | ParameterKind::Key => v.as_str().unwrap_or("").to_string(),
        ParameterKind::Image => crate::photos::name(m, v).unwrap_or("").to_string(),
        ParameterKind::YesNo => {
            let on = v.as_bool().unwrap_or(false);
            m.language.word(if on { "Yes" } else { "No" }).to_string()
        }
        ParameterKind::Number | ParameterKind::Integer => v.as_f64().map_or_else(String::new, title_number),
        ParameterKind::Length => v.as_f64().map_or_else(String::new, |x| m.field(x)),
        ParameterKind::Area => v.as_f64().map_or_else(String::new, |x| format!("{} m²", title_number(x))),
        ParameterKind::Volume => v.as_f64().map_or_else(String::new, |x| format!("{} m³", title_number(x))),
        ParameterKind::Angle => v.as_f64().map_or_else(String::new, |x| format!("{}°", title_number(x))),
    }
}

fn title_yes_no(m: &Model, on: bool) -> String {
    m.language.word(if on { "Yes" } else { "No" }).to_string()
}

/// What fields a viewport's title can fill: each parameter of its view and of the viewport, with the value it gives.
/// The names are those Properties shows (`View Name`, `View Scale`, project parameters' names…), written in braces.
fn title_parameter_list(m: &Model, view: impl Key, scale: f64, angle: f64, detail_number: Option<u64>) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut push = |name: &str, value: String| {
        if !out.iter().any(|(n, _)| n.eq_ignore_ascii_case(name)) {
            out.push((name.to_string(), value));
        }
    };
    push("View Name", m.view_name(view).unwrap_or_default().to_string());
    push("View Scale", m.units.scale(scale));
    if let Some(g) = crate::graphics::graphics_of(m, view) {
        let r = g.resolved(m);
        push("Detail Level", m.language.word(r.detail.name()).to_string());
        push("Visual Style", m.language.word(r.style.name()).to_string());
    }
    push("Rotation", format!("{}°", title_number(angle)));
    if let Some(n) = detail_number {
        push("Detail Number", n.to_string());
    }
    let Some(e) = m.elements.get(view) else { return out };
    match e {
        Element::Level(l) => {
            push("Associated Level", l.name.clone());
            push("Elevation", m.field(l.elevation));
            push("Computation Height", m.field(l.computation_height));
            push("Crop View", title_yes_no(m, l.crop.is_some()));
            push("Crop Region Visible", title_yes_no(m, l.crop_visible));
            push("Annotation Crop", title_yes_no(m, crate::annotation_crop::of(m, view).is_some_and(|a| a.on)));
        }
        Element::PlanView(p) => {
            let level = m.elements.id(p.level).and_then(|id| match m.elements.get(id) {
                Some(Element::Level(l)) => Some(l.name.clone()),
                _ => None,
            });
            if let Some(name) = level {
                push("Associated Level", name);
            }
            if let Some(parent) = p.parent {
                push("Parent View", m.view_name(parent).unwrap_or_default().to_string());
            }
            push("Crop View", title_yes_no(m, p.crop.is_some()));
            push("Crop Region Visible", title_yes_no(m, p.crop_visible));
            push("Annotation Crop", title_yes_no(m, crate::annotation_crop::of(m, view).is_some_and(|a| a.on)));
            push("Section Box", title_yes_no(m, p.section_box));
        }
        Element::Section(s) => {
            if let Some(n) = s.number.as_ref().filter(|n| !n.trim().is_empty()) {
                push("Number", n.clone());
            }
            let ty = s.type_name.clone().or_else(|| crate::headings::default_section_type(&m.section_types).cloned());
            if let Some(t) = ty {
                push("Type", t);
            }
            push("Near Clip Offset", s.near.map_or_else(|| m.language.word("Line").to_string(), |x| m.field(x)));
            push("Far Clip Offset", s.depth.map_or_else(|| m.language.word("No Clip").to_string(), |x| m.field(x)));
            push("Crop View", title_yes_no(m, s.crop.is_some()));
            push("Crop Region Visible", title_yes_no(m, s.crop_visible));
            push("Annotation Crop", title_yes_no(m, crate::annotation_crop::of(m, view).is_some_and(|a| a.on)));
        }
        Element::Elevation(s) => {
            if let Some(n) = s.number.as_ref().filter(|n| !n.trim().is_empty()) {
                push("Number", n.clone());
            }
            let ty = s.type_name.clone().or_else(|| crate::headings::default_elevation_type(&m.elevation_types).cloned());
            if let Some(t) = ty {
                push("Type", t);
            }
            push("Near Clip Offset", s.near.map_or_else(|| m.language.word("Line").to_string(), |x| m.field(x)));
            push("Far Clip Offset", s.depth.map_or_else(|| m.language.word("No Clip").to_string(), |x| m.field(x)));
            push("Crop View", title_yes_no(m, s.crop.is_some()));
            push("Crop Region Visible", title_yes_no(m, s.crop_visible));
            push("Annotation Crop", title_yes_no(m, crate::annotation_crop::of(m, view).is_some_and(|a| a.on)));
        }
        Element::DetailView(d) => {
            if !d.number.trim().is_empty() {
                push("Number", d.number.clone());
            }
            push("Parent View", m.view_name(d.parent).unwrap_or_default().to_string());
        }
        Element::DraftingView(v) => {
            if !v.number.trim().is_empty() {
                push("Number", v.number.clone());
            }
        }
        Element::View3D(v) => {
            push("Azimuth", format!("{}°", title_number(v.azimuth)));
            push("Elevation", format!("{}°", title_number(v.elevation)));
        }
        _ => {}
    }
    let category = m.parameter_category(e);
    for (name, p) in &m.parameters {
        if p.scope == crate::model::Scope::Instance && p.categories.iter().any(|c| c == category) {
            let v = e.params().and_then(|ps| ps.get(name)).cloned().unwrap_or(serde_json::Value::Null);
            push(name, title_parameter_value(m, p.kind, &v));
        }
    }
    out
}

/// Every parameter a viewport's title can fill, with the value each gives for this viewport: `View Name`, `View Scale`,
/// `Detail Level`, `Visual Style`, the view's own (its type, number, associated level…) and the project's parameters for
/// its category. The Properties tooltip lists these.
pub fn title_parameters(m: &Model, viewport: impl Key) -> Vec<(String, String)> {
    let Some(Element::Viewport(vp)) = m.elements.get(viewport) else { return Vec::new() };
    title_parameter_list(m, vp.view, vp.scale, vp.angle, vp.detail_number)
}

fn fill_title_template(template: &str, values: &BTreeMap<String, String>) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            out.push_str(&rest[open..]);
            return out;
        };
        let key = &after[..close];
        match values.get(&key.trim().to_lowercase()) {
            Some(v) => out.push_str(v),
            None => {
                out.push('{');
                out.push_str(key);
                out.push('}');
            }
        }
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    out
}

/// `template` with every `{Parameter}` the view has filled with its value, one line; a `{…}` no parameter names stays
/// as written. A viewport's detail number keeps its old place before the default template (`{View Name}`).
pub fn title_text_resolved(m: &Model, view: impl Key, scale: f64, angle: f64, detail_number: Option<u64>, template: &str) -> String {
    let values: BTreeMap<String, String> =
        title_parameter_list(m, view, scale, angle, detail_number).into_iter().map(|(n, v)| (n.to_lowercase(), v)).collect();
    let mut out = fill_title_template(template, &values).replace(['\n', '\r'], " ");
    if template == crate::model::DEFAULT_TITLE_TEXT
        && let Some(n) = detail_number
    {
        out = format!("{n} {out}");
    }
    out
}

/// What viewport `viewport`'s title says now: its template filled from its view, one line; none when it is no viewport
/// or its view is gone.
pub fn title_text(m: &Model, viewport: impl Key) -> Option<String> {
    let Some(Element::Viewport(vp)) = m.elements.get(viewport) else { return None };
    let ty = m.viewport_types.get(&vp.type_name).cloned().unwrap_or_default();
    Some(title_text_resolved(m, vp.view, vp.scale, vp.angle, vp.detail_number, &ty.title_text))
}

/// Whether view `view` takes a title under its frame on a sheet: every view but a schedule or a panel schedule, whose
/// title is their first row (as [`view_into`] says).
pub fn has_view_title(m: &Model, view: impl Key) -> bool {
    matches!(m.elements.get(view), Some(e) if m.view_name(view).is_some() && !matches!(e, Element::Schedule(_) | Element::PanelSchedule(_)))
}

/// An annotation family drawn as a viewport title: its family, its resolved parameter values and its paper anchor.
struct FamilyTitle {
    name: String,
    values: BTreeMap<String, crate::family::Val>,
    at: P2,
}

/// Where a viewport's title stands, and what it is lettered with: its name, rule and scale on paper in mm, and the box
/// they take; or its annotation family's values and anchor. Computed once for drawing, bounds, automatic placement and
/// the mouse.
struct TitlePlan {
    name: String,
    /// None when the automatic scale line is hidden (`title_scale_visible` off): no scale text, layout, place or bounds.
    scale: Option<String>,
    /// None: the built-in single-stroke lettering, 3 mm for the name and 2 mm for the scale.
    tt: Option<crate::text::TextType>,
    scale_tt: Option<crate::text::TextType>,
    name_layout: Option<crate::text::Layout>,
    scale_layout: Option<crate::text::Layout>,
    /// Paper mm: the line's left end and height, and the line's length (name width plus `rule_extra`).
    x: f64,
    rule_y: f64,
    rule_len: f64,
    rule_visible: bool,
    /// Paper mm, top left of the name's and the scale's layout (for a project text type); for the built-in lettering,
    /// where the legacy drawing puts their left ends.
    name_at: P2,
    scale_at: Option<P2>,
    /// Paper mm, the least and greatest corners of the title as drawn (including its border when its type has one).
    bounds: [P2; 2],
    /// The annotation family drawing the title when its source is a family; none for the standard title.
    family: Option<FamilyTitle>,
}

impl TitlePlan {
    fn color(&self) -> Rgb {
        self.tt.as_ref().map_or(INK, |t| Rgb(t.color[0], t.color[1], t.color[2]))
    }
}

/// How far along a rule `line_len` mm long a text `width` mm wide sits, mm from the rule's left end.
fn title_shift(alignment: TitleAlign, line_len: f64, width: f64) -> f64 {
    match alignment {
        TitleAlign::Left => 0.0,
        TitleAlign::Center => (line_len - width) / 2.0,
        TitleAlign::Right => line_len - width,
    }
}

/// The title of view `view` at 1 : `scale`, turned `angle` degrees about its centre at paper point `at`, as `style`
/// sets it. None when its view takes no title, the title is hidden or the view can't be framed.
fn title_plan(
    m: &Model,
    view: impl Key,
    scale: f64,
    angle: f64,
    at: P2,
    detail_number: Option<u64>,
    style: &TitleStyle,
) -> Option<TitlePlan> {
    if !has_view_title(m, view) || (style.source == TitleSource::Standard && !style.visible) {
        return None;
    }
    let P2(w, h) = size(m, view, scale)?;
    // From the edge of a cropped section, not of the room its levels' names take either side of it.
    let wide = m.section_geometry(view).filter(|v| v.crop.is_some()).map_or(w, |v| w.min(v.start.dist(v.end) / scale + 2.0 * ROOM));
    let (s, c) = crate::render::sin_cos_degrees(angle);
    let (s, c) = (f64::from(s).abs(), f64::from(c).abs());
    let (across, up) = (wide / 2.0 * c + h / 2.0 * s, w / 2.0 * s + h / 2.0 * c);
    let left = at.0 - across;
    // Under the annotation that runs past the frame on the side that lies at the bottom.
    let past = past_used(m, view, scale);
    let bottom = at.1 + turned_box(P2(w, h), past, angle)[1].min(-up);
    let x = left + style.margin + style.offset.0;
    let y0 = bottom + style.offset.1;
    if style.source == TitleSource::Family {
        let hf = style.family.as_ref()?;
        let family = m.families.get(&hf.family).filter(|f| f.is_annotation())?;
        let values = title_family_values(m, hf, family, view, scale, angle, detail_number).ok()?;
        let [lo, hi] = crate::family::annotation::bounds(m, family, &values).ok()??;
        let at = P2(x + hf.offset[0], y0 + hf.offset[1]);
        return Some(TitlePlan {
            name: String::new(),
            scale: None,
            tt: None,
            scale_tt: None,
            name_layout: None,
            scale_layout: None,
            x: at.0,
            rule_y: at.1,
            rule_len: 0.0,
            rule_visible: false,
            name_at: at,
            scale_at: None,
            bounds: [P2(at.0 + lo.0, at.1 + lo.1), P2(at.0 + hi.0, at.1 + hi.1)],
            family: Some(FamilyTitle { name: hf.family.clone(), values, at }),
        });
    }
    let name = title_text_resolved(m, view, scale, angle, detail_number, &style.text);
    let tt = style.format.clone();
    match tt {
        None => {
            // The built-in lettering, exactly as it always drew: 3 mm name, 2 mm scale.
            const NAME: f64 = 3.0;
            const SCALE: f64 = 2.0;
            let name_width = f64::from(font::width(&name, (NAME * DENSITY) as f32)) / DENSITY;
            let rule_len = name_width + style.rule_extra;
            let name_at = P2(x + title_shift(style.alignment, rule_len, name_width), y0 - 5.0);
            let rule_y = y0 - 8.0;
            let mut lo = P2(name_at.0, y0 - 6.5);
            let mut hi = P2(name_at.0 + name_width, y0 - 3.5);
            if style.rule_visible {
                lo = P2(lo.0.min(x), lo.1.min(rule_y));
                hi = P2(hi.0.max(x + rule_len), hi.1.max(rule_y));
            }
            let (scale, scale_at) = if style.scale_visible {
                let scale_text = m.units.scale(scale);
                let scale_width = f64::from(font::width(&scale_text, (SCALE * DENSITY) as f32)) / DENSITY;
                let scale_at = P2(x + title_shift(style.alignment, rule_len, scale_width), y0 - 11.0);
                lo = P2(lo.0.min(scale_at.0), lo.1.min(y0 - 12.0));
                hi = P2(hi.0.max(scale_at.0 + scale_width), hi.1.max(y0 - 10.0));
                (Some(scale_text), Some(scale_at))
            } else {
                (None, None)
            };
            Some(TitlePlan {
                name,
                scale,
                tt: None,
                scale_tt: None,
                name_layout: None,
                scale_layout: None,
                x,
                rule_y,
                rule_len,
                rule_visible: style.rule_visible,
                name_at,
                scale_at,
                bounds: [lo, hi],
                family: None,
            })
        }
        Some(tt) => {
            let name_layout = crate::text::layout(&tt, &name, &crate::text::styles(&tt, &name, false, &[]));
            let h_name = tt.size;
            let rule_y = y0 - 5.0 - h_name;
            let rule_len = name_layout.width + style.rule_extra;
            let name_at = P2(x + title_shift(style.alignment, rule_len, name_layout.width), y0 - 3.5);
            let frame_of = |tt: &crate::text::TextType, layout: &crate::text::Layout, top_left: P2| -> [P2; 2] {
                let by = if tt.border { tt.border_offset } else { 0.0 };
                let [l, top, r, b] = layout.frame(by);
                [P2(top_left.0 + l, top_left.1 - b), P2(top_left.0 + r, top_left.1 - top)]
            };
            let a = frame_of(&tt, &name_layout, name_at);
            let mut lo = a[0];
            let mut hi = a[1];
            if style.rule_visible {
                lo = P2(lo.0.min(x), lo.1.min(rule_y));
                hi = P2(hi.0.max(x + rule_len), hi.1.max(rule_y));
            }
            let (scale, scale_tt, scale_layout, scale_at) = if style.scale_visible {
                let scale_text = m.units.scale(scale);
                let scale_tt = tt.scaled(2.0 / 3.0);
                let scale_layout = crate::text::layout(&scale_tt, &scale_text, &crate::text::styles(&scale_tt, &scale_text, false, &[]));
                let scale_at = P2(x + title_shift(style.alignment, rule_len, scale_layout.width), rule_y - 2.0);
                let b = frame_of(&scale_tt, &scale_layout, scale_at);
                lo = P2(lo.0.min(b[0].0), lo.1.min(b[0].1));
                hi = P2(hi.0.max(b[1].0), hi.1.max(b[1].1));
                (Some(scale_text), Some(scale_tt), Some(scale_layout), Some(scale_at))
            } else {
                (None, None, None, None)
            };
            Some(TitlePlan {
                name,
                scale,
                tt: Some(tt),
                scale_tt,
                name_layout: Some(name_layout),
                scale_layout,
                x,
                rule_y,
                rule_len,
                rule_visible: style.rule_visible,
                name_at,
                scale_at,
                bounds: [lo, hi],
                family: None,
            })
        }
    }
}

/// The values an annotation family set as a viewport title reads: its constants, its parameter bindings resolved from the
/// view's title values (`{View Name}`, `{View Scale}`…), and the view's title values themselves as text.
fn title_family_values(
    m: &Model,
    hf: &HeadingFamily,
    family: &crate::family::Family,
    view: impl Key,
    scale: f64,
    angle: f64,
    detail_number: Option<u64>,
) -> Result<BTreeMap<String, crate::family::Val>, String> {
    let parameters = title_parameter_list(m, view, scale, angle, detail_number);
    let fields: BTreeMap<String, String> = parameters.iter().map(|(n, v)| (n.to_lowercase(), v.clone())).collect();
    let value = |name: &str, text: &str| -> serde_json::Value {
        let kind = family.parameters.iter().find(|p| p.name == name).map(|p| p.kind);
        match kind {
            Some(k) if k.text() => serde_json::Value::String(text.to_string()),
            Some(crate::family::Kind::YesNo) => {
                serde_json::Value::Bool(matches!(text.trim().to_ascii_lowercase().as_str(), "yes" | "true" | "1"))
            }
            Some(_) => {
                text.trim().parse::<f64>().ok().map(serde_json::Value::from).unwrap_or_else(|| serde_json::Value::String(text.to_string()))
            }
            None => serde_json::Value::String(text.to_string()),
        }
    };
    let mut instance = BTreeMap::new();
    for (name, text) in &hf.params {
        instance.insert(name.clone(), value(name, text));
    }
    for (name, template) in &hf.bindings {
        let text = fill_title_template(template, &fields).replace(['\n', '\r'], " ");
        instance.insert(name.clone(), value(name, &text));
    }
    let type_name = hf.type_name(family);
    let mut values = family.values(type_name, &instance)?;
    for (name, text) in parameters {
        values.insert(name, crate::family::Val::Text(text));
    }
    Ok(values)
}

/// The box viewport `viewport`'s title takes on its paper, mm: `[least, greatest]`, including its border when its text
/// type has one. None when the viewport is no viewport, its view takes no title (a schedule), its title is hidden or
/// its view can't be framed.
pub fn title_bounds(m: &Model, viewport: impl Key) -> Option<[P2; 2]> {
    let Some(Element::Viewport(vp)) = m.elements.get(viewport) else { return None };
    title_plan(m, vp.view, vp.scale, vp.angle, vp.at, vp.detail_number, &TitleStyle::of(m, vp)).map(|p| p.bounds)
}

/// The box round a frame `size` across and up with `past` of it on each side (left, bottom, right, top), all turned `angle`
/// degrees about the frame's middle: left, bottom, right and top from there.
fn turned_box(size: P2, past: [f64; 4], angle: f64) -> [f64; 4] {
    let [left, bottom, right, top] = past;
    let (x, y) = ([-size.0 / 2.0 - left, size.0 / 2.0 + right], [-size.1 / 2.0 - bottom, size.1 / 2.0 + top]);
    let (sin, cos) = crate::render::sin_cos_degrees(angle);
    let (sin, cos) = (f64::from(sin), f64::from(cos));
    let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for (x, y) in [(x[0], y[0]), (x[1], y[0]), (x[1], y[1]), (x[0], y[1])] {
        let (px, py) = (x * cos - y * sin, x * sin + y * cos);
        b = [b[0].min(px), b[1].min(py), b[2].max(px), b[3].max(py)];
    }
    b
}

/// The complete view, the annotation its margins keep past its frame and its title on paper: left, bottom, right and top relative to the view's centre. `angle` is the
/// viewport's turn, counter-clockwise about its centre; `title` is how its title is set.
fn footprint(
    m: &Model,
    on: Guid,
    view: impl Key,
    scale: f64,
    angle: f64,
    detail_number: Option<u64>,
    title: &TitleStyle,
) -> Option<[f64; 4]> {
    let P2(w, h) = size_on(m, m.elements.id(on), view, scale)?;
    let mut b = turned_box(P2(w, h), past_used(m, view, scale), angle);
    if let Some(plan) = title_plan(m, view, scale, angle, P2(0.0, 0.0), detail_number, title) {
        b = [b[0].min(plan.bounds[0].0), b[1].min(plan.bounds[0].1), b[2].max(plan.bounds[1].0), b[3].max(plan.bounds[1].1)];
    }
    Some(b)
}

/// The box around `size` mm of paper turned `angle` about its centre, relative to it.
fn turned(P2(w, h): P2, angle: f64) -> [f64; 4] {
    let (s, c) = crate::render::sin_cos_degrees(angle);
    let (s, c) = (f64::from(s).abs(), f64::from(c).abs());
    let (across, up) = ((w * c + h * s) / 2.0, (w * s + h * c) / 2.0);
    [-across, -up, across, up]
}

/// Where views go by default on a sheet: the box they keep inside (its title block's drawing area, else the border 5 mm
/// in), the title block they keep clear of (none in a drawing area, or on a sheet with no title block), the middle the
/// first goes in, and the paper, mm.
struct Room {
    inside: [f64; 4],
    title: Option<[f64; 4]>,
    middle: P2,
    paper: P2,
}

/// The [`Room`] of sheet `sheet`: its title block type's drawing area, else its paper inside the standard's margins, over
/// the standard's title box when it has a title block; an A3's for anything else.
fn room(m: &Model, sheet: impl Key) -> Room {
    let guid = m.guid(sheet);
    let sh = m.sheet(guid);
    let paper = m.sheet_paper(guid).unwrap_or(P2(420.0, 297.0));
    let placed = m.title_block_on(guid).and_then(|(_, a)| Some((m.families.get(&a.family)?, a)));
    if let Some([lo, hi]) = placed.and_then(|(f, a)| f.drawing_area_of(&a.type_name).ok().flatten()) {
        return Room { inside: [lo.0, lo.1, hi.0, hi.1], title: None, middle: (lo + hi) * 0.5, paper };
    }
    let margins = m.standard_margins(&paper_size_name(paper));
    let right = paper.0 - margins.right;
    // A title block with no drawing area: keep clear of what it draws in the bottom right corner.
    let title = if sh.is_none() || placed.is_some() {
        title_frame(m, guid).filter(|_| placed.is_some()).map(|[lo, hi]| [lo.0, lo.1, hi.0, hi.1]).or(Some([
            right - margins.title_width.min(paper.0 - margins.left - margins.right),
            margins.bottom,
            right,
            margins.bottom + margins.title_height,
        ]))
    } else {
        None
    };
    // A title block drawn over the whole paper says nothing of where views go: the standard's box stands for it.
    let title = title.map(|t| {
        if t[2] - t[0] > paper.0 * 0.9 && t[3] - t[1] > paper.1 * 0.9 {
            [
                right - margins.title_width.min(paper.0 - margins.left - margins.right),
                margins.bottom,
                right,
                margins.bottom + margins.title_height,
            ]
        } else {
            t
        }
    });
    let above = title.map_or(margins.bottom, |t| t[3]);
    Room {
        inside: [margins.left + 5.0, margins.bottom + 5.0, right - 5.0, paper.1 - margins.top - 5.0],
        title,
        middle: P2((margins.left + right) / 2.0, (above + paper.1 - margins.top) / 2.0),
        paper,
    }
}

/// The size a paper of `paper` mm is named, landscape or portrait (`A3`), else its width by height: what the standard's
/// margins and folding marks are looked up by.
pub(crate) fn paper_size_name(paper: P2) -> String {
    crate::model::PAPER_SIZES
        .iter()
        .find(|s| {
            crate::model::paper(s).is_some_and(|p| {
                (p.0 - paper.0).abs() < 0.1 && (p.1 - paper.1).abs() < 0.1 || (p.0 - paper.1).abs() < 0.1 && (p.1 - paper.0).abs() < 0.1
            })
        })
        .map_or_else(|| format!("{} x {}", paper.0, paper.1), |s| (*s).to_string())
}

/// Footprint `b` of a view, relative to its centre, moved to stand at `p`.
fn moved(b: [f64; 4], p: P2) -> [f64; 4] {
    [b[0] + p.0, b[1] + p.1, b[2] + p.0, b[3] + p.1]
}

/// Where view `view` at 1 : `scale` goes on sheet `sheet` by default: in its usual middle when
/// free, otherwise beside or below another view or in a corner, clear of their titles and the
/// title block, or inside the title block's drawing area when it gives one. When no candidate
/// fits, continue right of all the views, off the paper without stacking.
pub fn spot(m: &Model, sheet: impl Key, view: impl Key, scale: f64, angle: f64) -> P2 {
    spot_with_title(m, m.guid(sheet), view, scale, angle, None, &TitleStyle::default())
}

fn spot_with_title(m: &Model, sheet: Guid, view: impl Key, scale: f64, angle: f64, detail_number: Option<u64>, title: &TitleStyle) -> P2 {
    free_spot(m, sheet, view, scale, angle, detail_number, title)
        .unwrap_or_else(|| past_paper(m, sheet, footprint(m, sheet, view, scale, angle, detail_number, title).unwrap_or([0.0; 4])))
}

/// Where what takes `taken` goes when the paper has no room for it.
fn past_paper(m: &Model, sheet: Guid, taken: [f64; 4]) -> P2 {
    // Keep overflow backgrounds wholly beyond the paper so they cannot erase its border or title block.
    let Room { middle, paper, inside, .. } = room(m, sheet);
    let right = placed(m, sheet).iter().map(|b| b[2]).reduce(f64::max).unwrap_or(inside[2]);
    P2(right.max(paper.0) + GAP - taken[0], middle.1)
}

/// Where a schedule's viewport `size` mm large, turned `angle`, goes on sheet `sheet` when not told; and whether the paper
/// holds it there.
pub fn clear_spot(m: &Model, sheet: impl Key, size: P2, angle: f64) -> (P2, bool) {
    let (sheet, taken) = (m.guid(sheet), turned(size, angle));
    match free_box(m, sheet, taken) {
        Some(at) => (at, true),
        None => (past_paper(m, sheet, taken), false),
    }
}

/// The footprints of the views on sheet `sheet`, where they stand.
fn placed(m: &Model, sheet: Guid) -> Vec<[f64; 4]> {
    m.on_sheet(sheet)
        .into_iter()
        .filter_map(|id| match m.elements.get(id) {
            Some(Element::Viewport(v)) if v.sheet == sheet && (v.split.is_some() || v.continues.is_some()) => {
                Some(moved(turned(viewport_size(m, v)?, v.angle), v.at))
            }
            Some(Element::Viewport(v)) if v.sheet == sheet => {
                Some(moved(footprint(m, sheet, v.view, v.scale, v.angle, v.detail_number, &TitleStyle::of(m, v))?, v.at))
            }
            _ => None,
        })
        .collect()
}

/// [`spot`] when it finds view `view` at 1 : `scale` a place in the sheet's room; none when the view must go off the paper.
fn free_spot(m: &Model, sheet: Guid, view: impl Key, scale: f64, angle: f64, detail_number: Option<u64>, title: &TitleStyle) -> Option<P2> {
    free_box(m, sheet, footprint(m, sheet, view, scale, angle, detail_number, title).unwrap_or([0.0; 4]))
}

/// The free spot on sheet `sheet` for what takes `taken` about its centre.
fn free_box(m: &Model, sheet: Guid, taken: [f64; 4]) -> Option<P2> {
    let Room { inside: [west, south, east, north], title: reserved_title, middle, .. } = room(m, sheet);
    let placed = placed(m, sheet);
    let reserved: Vec<[f64; 4]> = placed.iter().copied().chain(reserved_title).collect();
    // Candidate coordinates subtract and add half sizes; tolerate only their floating-point roundoff.
    let eps = 1e-9;
    let apart = |a: [f64; 4], b: &[f64; 4]| {
        a[2] + GAP <= b[0] + eps || b[2] + GAP <= a[0] + eps || a[3] + GAP <= b[1] + eps || b[3] + GAP <= a[1] + eps
    };
    let free = |p: &P2| {
        let b = moved(taken, *p);
        b[0] + eps >= west && b[1] + eps >= south && b[2] <= east + eps && b[3] <= north + eps && reserved.iter().all(|o| apart(b, o))
    };
    if placed.is_empty() && free(&middle) {
        return Some(middle);
    }
    let right = placed.iter().map(|b| b[2]).reduce(f64::max).unwrap_or(east);
    let beside = P2(right + GAP - taken[0], middle.1);
    if free(&beside) {
        return Some(beside);
    }
    let mut spots: Vec<P2> = reserved
        .iter()
        .flat_map(|o| [P2(o[2] + GAP - taken[0], o[3] - taken[3]), P2(o[0] - taken[0], o[1] - GAP - taken[3])])
        .chain([
            P2(west - taken[0], north - taken[3]),
            P2(west - taken[0], south - taken[1]),
            P2(east - taken[2], north - taken[3]),
            P2(east - taken[2], south - taken[1]),
        ])
        .collect();
    // Prefer the topmost free candidate, then the leftmost.
    spots.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.total_cmp(&b.0)));
    spots.into_iter().find(free)
}

/// [`spot`], refused when the view and its title are larger than the drawing area its sheet's title block gives.
#[allow(clippy::too_many_arguments)]
pub fn automatic_center(
    m: &Model,
    sheet: impl Key,
    view: impl Key,
    scale: f64,
    angle: f64,
    detail_number: Option<u64>,
    title: &TitleStyle,
) -> Result<P2, String> {
    let sheet = m.guid(sheet);
    let area = m.title_block_on(sheet).and_then(|(_, a)| m.families.get(&a.family)?.drawing_area_of(&a.type_name).ok().flatten());
    if let Some([lo, hi]) = area {
        let b = footprint(m, sheet, view, scale, angle, detail_number, title)
            .ok_or_else(|| "the viewport frame cannot be measured at this scale".to_string())?;
        let (taken, available) = (P2(b[2] - b[0], b[3] - b[1]), hi - lo);
        if taken.0 > available.0 || taken.1 > available.1 {
            return Err(format!(
                "the viewport frame and its title are {:.1} × {:.1} mm at 1 : {scale}, and the title block's drawing area {:.1} × \
                 {:.1} mm: choose a smaller view scale or give `at`",
                taken.0, taken.1, available.0, available.1
            ));
        }
    }
    Ok(spot_with_title(m, sheet, view, scale, angle, detail_number, title))
}

/// What to say of view `view` at 1 : `scale` standing at `at` on sheet `sheet` when it, or its title, reaches past
/// the paper's edge: nothing when the paper holds it.
#[allow(clippy::too_many_arguments)]
pub fn off_paper(
    m: &Model,
    sheet: impl Key,
    view: impl Key,
    scale: f64,
    at: P2,
    angle: f64,
    detail_number: Option<u64>,
    title: &TitleStyle,
) -> Option<String> {
    let Room { paper, .. } = room(m, sheet);
    let b = moved(footprint(m, m.guid(sheet), view, scale, angle, detail_number, title)?, at);
    let eps = 1e-6;
    (b[0] < -eps || b[1] < -eps || b[2] > paper.0 + eps || b[3] > paper.1 + eps).then(|| {
        format!(
            "the view and its title, {:.1} × {:.1} mm at 1 : {scale}, reach past the {:.1} × {:.1} mm paper: give `at`, a \
             smaller `scale` or a larger sheet",
            b[2] - b[0],
            b[3] - b[1],
            paper.0,
            paper.1
        )
    })
}

/// `text` with its left end at paper point `at` (mm), capitals `height` mm tall.
fn left(d: &mut Drawing, text: &str, at: P2, height: f64) {
    let h = (height * DENSITY) as f32;
    let (x, y) = d.view.px(at);
    d.text(text, (x + font::width(text, h) / 2.0, y), h, INK);
}

/// Draw standard folding marks (marcas de dobramento) as specified in NBR 17067.
fn draw_folding_marks(d: &mut Drawing, paper: P2, size: &str, margins: crate::standards::SheetMargins) {
    let s = crate::model::paper_name(size);
    let x_folds: &[f64] = match s.as_str() {
        "A3" => &[210.0],
        "A2" => &[210.0, 402.0],
        "A1" => &[210.0, 395.0, 580.0, 765.0],
        "A0" => &[210.0, 395.0, 580.0, 765.0, 950.0, 1135.0],
        _ => &[],
    };
    for &dist_from_right in x_folds {
        let x = paper.0 - dist_from_right;
        if x > margins.left && x < paper.0 - margins.right {
            d.line(&[P2(x, 0.0), P2(x, margins.bottom)], Pen::FINE, INK, false);
            d.line(&[P2(x, paper.1 - margins.top), P2(x, paper.1)], Pen::FINE, INK, false);
        }
    }
    let y_folds: &[f64] = match s.as_str() {
        "A2" | "A1" => &[297.0],
        "A0" => &[297.0, 594.0],
        _ => &[],
    };
    for &y in y_folds {
        if y < paper.1 - margins.top {
            d.line(&[P2(0.0, y), P2(margins.left, y)], Pen::FINE, INK, false);
            d.line(&[P2(paper.0 - margins.right, y), P2(paper.0, y)], Pen::FINE, INK, false);
        }
    }
}

/// The standard's folding marks on sheet `id`'s paper, where its title block's family prints them (`folding_marks`) and the
/// standard has them; none on a sheet with no title block.
fn folding_marks(d: &mut Drawing, m: &Model, id: impl Key, paper: P2) {
    let Some((_, a)) = m.title_block_on(id) else { return };
    if !m.families.get(&a.family).is_some_and(|f| f.folding_marks) {
        return;
    }
    let size = paper_size_name(paper);
    let margins = m.standard_margins(&size);
    if margins.folding_marks {
        draw_folding_marks(d, paper, &size, margins);
    }
}

/// A part of a schedule's table lettered on paper: its text type (none keeps the built-in single-stroke lettering), its
/// height in px for that lettering, its colour and the fill behind its cells.
#[derive(Clone)]
struct ZoneFace {
    tt: Option<crate::text::TextType>,
    px: f32,
    color: Rgb,
    background: Option<Rgb>,
    /// Embolden the built-in single-stroke lettering, where a conditional format asks for bold and no outline font is used.
    bold: bool,
}

impl ZoneFace {
    /// It in the text type its cell's override names, among `types`.
    fn typed(&self, types: &BTreeMap<String, crate::text::TextType>, look: Option<&schedule::CellLook>) -> std::borrow::Cow<'_, ZoneFace> {
        let Some(tt) = look.and_then(|l| l.text_type.as_ref()).and_then(|n| types.get(n)) else { return std::borrow::Cow::Borrowed(self) };
        std::borrow::Cow::Owned(ZoneFace {
            tt: Some(tt.clone()),
            px: (tt.size * DENSITY) as f32,
            color: rgb(tt.color),
            background: self.background,
            bold: false,
        })
    }

    fn with_look(&self, look: &schedule::CellLook) -> ZoneFace {
        let mut face = self.clone();
        if let Some(c) = look.text_color {
            face.color = rgb(c);
        }
        if look.bold {
            match &mut face.tt {
                Some(tt) => tt.bold = true,
                None => face.bold = true,
            }
        }
        face
    }

    fn text_height(&self) -> f32 {
        match &self.tt {
            Some(tt) => (tt.size * DENSITY) as f32,
            None => self.px,
        }
    }

    fn pitch(&self) -> f32 {
        match &self.tt {
            Some(tt) => (crate::text::LINE_PITCH * tt.size * DENSITY) as f32,
            None => self.px * 1.5,
        }
    }

    fn line_width(&self, line: &str) -> f32 {
        match &self.tt {
            Some(tt) => {
                let layout = crate::text::layout(tt, line, &crate::text::styles(tt, line, false, &[]));
                render::label_width(&layout, line, DENSITY as f32)
            }
            None => font::width(line, self.px),
        }
    }

    fn measure(&self, text: &str) -> f32 {
        text.split('\n').map(|line| self.line_width(line)).fold(0.0, f32::max)
    }

    /// The height of `text`'s lines one under another, px.
    fn block_height(&self, text: &str) -> f32 {
        let lines = text.split('\n').count().max(1) as f32;
        (lines - 1.0) * self.pitch() + self.text_height()
    }
}

fn rgb(c: [u8; 3]) -> Rgb {
    Rgb(c[0], c[1], c[2])
}

/// The lettering of `zone`: only the text type it is given (`tt`), with its font, size, bold/italic/underline, width
/// factor and colour; without one, the built-in single-stroke lettering. The zone's background still fills it; direct
/// font fields kept on old files are ignored.
fn zone_face(tt: Option<&crate::text::TextType>, zone: schedule::Zone, style: &schedule::TextStyle) -> ZoneFace {
    let background = style.background.map(rgb);
    let (tt, color, px) = match tt {
        Some(tt) => (Some(tt.clone()), rgb(tt.color), (tt.size * DENSITY) as f32),
        None => (
            None,
            INK,
            match zone {
                schedule::Zone::Title => TITLE_TEXT,
                _ => CELL_TEXT,
            },
        ),
    };
    ZoneFace { tt, px, color, background, bold: false }
}

/// `text` wrapped at spaces to `max_width`, each existing line kept; a word wider than the width stays in one piece.
fn wrap_text(face: &ZoneFace, text: &str, max_width: f32) -> String {
    if max_width <= 0.0 {
        return text.to_string();
    }
    let mut out: Vec<String> = Vec::new();
    for para in text.split('\n') {
        if para.trim().is_empty() {
            out.push(String::new());
            continue;
        }
        let mut line = String::new();
        for word in para.split_whitespace() {
            if line.is_empty() {
                line.push_str(word);
            } else {
                let candidate = format!("{line} {word}");
                if face.line_width(&candidate) <= max_width {
                    line = candidate;
                } else {
                    out.push(std::mem::take(&mut line));
                    line.push_str(word);
                }
            }
        }
        out.push(line);
    }
    out.join("\n")
}

/// Draw `text` centred on `(x, y)` in a face's lettering and colour: a text type's outlines, or the built-in strokes.
fn draw_text(d: &mut Drawing, face: &ZoneFace, text: &str, x: f32, y: f32) {
    match &face.tt {
        Some(tt) => {
            let layout = crate::text::layout(tt, text, &crate::text::styles(tt, text, false, &[]));
            render::draw_label(d, &layout, text, (x, y), [face.color.0, face.color.1, face.color.2], DENSITY as f32);
        }
        None => {
            if face.bold {
                d.text(text, (x + 0.5, y), face.px, face.color);
            }
            d.text(text, (x, y), face.px, face.color);
        }
    }
}

/// `text`'s lines in a cell from `left`, `width` wide, `top`..`top + height`: each line aligned left, centre or right, the
/// block set at the top, middle or bottom.
#[allow(clippy::too_many_arguments)]
fn draw_lines(
    d: &mut Drawing,
    face: &ZoneFace,
    text: &str,
    left: f32,
    width: f32,
    top: f32,
    height: f32,
    alignment: schedule::Alignment,
    orientation: schedule::HeadingOrientation,
    pad_x: f32,
    vertical: schedule::VerticalAlignment,
    pad_y: f32,
) {
    let block_h = face.block_height(text);
    let block_top = match vertical {
        schedule::VerticalAlignment::Top => top + pad_y,
        schedule::VerticalAlignment::Middle => top + (height - block_h) / 2.0,
        schedule::VerticalAlignment::Bottom => top + height - pad_y - block_h,
    };
    let pitch = face.pitch();
    let cap = face.text_height();
    if orientation == schedule::HeadingOrientation::Vertical {
        let start = d.prims.len();
        let cx = match alignment {
            schedule::Alignment::Left => left + pad_x + cap / 2.0,
            schedule::Alignment::Center => left + width / 2.0,
            schedule::Alignment::Right => left + width - pad_x - cap / 2.0,
        };
        for (i, line) in text.split('\n').enumerate() {
            draw_text(d, face, line, cx, block_top + cap / 2.0 + i as f32 * pitch);
        }
        d.rotate_from(start, (cx, block_top + block_h / 2.0), 90.0);
        return;
    }
    for (i, line) in text.split('\n').enumerate() {
        let line_w = face.line_width(line);
        let x = match alignment {
            schedule::Alignment::Left => left + pad_x + line_w / 2.0,
            schedule::Alignment::Center => left + width / 2.0,
            schedule::Alignment::Right => left + width - pad_x - line_w / 2.0,
        };
        draw_text(d, face, line, x, block_top + cap / 2.0 + i as f32 * pitch);
    }
}

/// A schedule's table: its headings; its rows' cells as shown, its totals' last; each column's width, px and how its heading
/// and cells align and its heading is turned; whether it has totals; its four zones' faces; its title, row heights, padding,
/// vertical alignment, striping, conditional looks and rules.
#[derive(Clone)]
struct Table {
    /// The title as drawn: the schedule's name in the title zone's letter case.
    title: String,
    headings: Vec<String>,
    rows: Vec<Vec<String>>,
    /// The pictures its cells show, each by its row and its column; the cell's text is empty.
    photos: BTreeMap<(usize, usize), crate::texture::Picture>,
    widths: Vec<f32>,
    alignments: Vec<schedule::Alignment>,
    cell_orientations: Vec<schedule::HeadingOrientation>,
    cell_verticals: Vec<schedule::VerticalAlignment>,
    heading_alignments: Vec<schedule::Alignment>,
    orientations: Vec<schedule::HeadingOrientation>,
    heading_verticals: Vec<schedule::VerticalAlignment>,
    total_alignments: Vec<schedule::Alignment>,
    total_orientations: Vec<schedule::HeadingOrientation>,
    total_verticals: Vec<schedule::VerticalAlignment>,
    /// What each row is.
    kinds: Vec<Reading>,
    /// Headings that stand over several columns' own: the first of them, the one after the last, and what it says.
    over: Vec<(usize, usize, String)>,
    /// The height they take at the top of the heading row, px; 0 without one.
    over_h: f32,
    /// The project text type it is lettered in; none keeps the built-in single-stroke lettering.
    #[cfg_attr(not(test), allow(dead_code))]
    lettering: Option<crate::text::TextType>,
    title_face: ZoneFace,
    heading_faces: Vec<ZoneFace>,
    cell_faces: Vec<ZoneFace>,
    total_faces: Vec<ZoneFace>,
    /// Each column's own border line styles (heading and cells, each already fallen back to the legacy whole-column
    /// style), legacy pen and width on paper, when it has them.
    column_borders: Vec<ColumnBorders>,
    title_visible: bool,
    title_alignment: schedule::Alignment,
    title_orientation: schedule::HeadingOrientation,
    /// A body row's height at its base, px (without an own row height or wrapping growth).
    #[cfg_attr(not(test), allow(dead_code))]
    row: f32,
    /// Its heading row's height, px: taller when a heading is turned on its side or wrapped.
    head: f32,
    title_row: f32,
    /// Each displayed row's height, px: the body rows and, with totals, the totals row last.
    row_heights: Vec<f32>,
    pad_x: f32,
    pad_y: f32,
    title_vertical: schedule::VerticalAlignment,
    stripe: Option<Rgb>,
    looks: Vec<Vec<schedule::CellLook>>,
    stripe_other: Option<Rgb>,
    /// The text types its overrides name.
    types: BTreeMap<String, crate::text::TextType>,
    /// The lines under its title, each with its lettering, where it stands across and its height, all within `title_row`.
    lines: Vec<(String, ZoneFace, schedule::Alignment, f32)>,
    /// With its headings down a side ([`aside`]): which, an element's column on paper, each row's own size and the headings'.
    side: schedule::layout::Side,
    column: Option<f32>,
    own_sizes: Vec<Option<f32>>,
    heading_size: Option<f32>,
    rules: schedule::Rules,
    border_pen: Option<Pen>,
    border_line_style: Option<String>,
    border_weight_mm: Option<f64>,
}

/// What a row of a laid-out table is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reading {
    /// An element's, or some elements': which of them, down the table.
    Cells(usize),
    /// A group's heading, across the table, `level` groups in.
    Opens {
        level: usize,
    },
    /// A group's totals: what they are of is said across the columns from the first of these to before the second.
    Closes {
        from: usize,
        to: usize,
    },
    /// An empty line after a group.
    Blank,
    /// A line of the schedule within it, or its headings.
    Within {
        heading: bool,
    },
    Totals,
}

impl Reading {
    /// Whether it is lettered as totals are.
    fn sums(self) -> bool {
        matches!(self, Reading::Closes { .. } | Reading::Totals)
    }

    /// The columns text stands across in a table of `n`, where it does.
    fn across(self, n: usize) -> Option<(usize, usize)> {
        match self {
            Reading::Opens { .. } => Some((0, n)),
            Reading::Closes { from, to } if to > from + 1 => Some((from, to)),
            _ => None,
        }
    }
}

/// What a group's heading and what its totals are of are lettered in, over their own face.
const HEADED: schedule::CellLook =
    schedule::CellLook { text_color: None, background: None, bold: true, alignment: None, text_type: None, border: None };

/// How far in a group's heading stands for each group round it, px.
const INDENT: f32 = 3.0 * DENSITY as f32;

/// Which part of a column a line belongs to, for its own border line style: its heading's lines, its cells' lines, or
/// the line under the heading shared by both (the heading's style, else the cells').
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BorderZone {
    Heading,
    Cells,
    Boundary,
}

/// One column's own border line styles (heading and cells, each already fallen back to the legacy whole-column style),
/// its legacy pen and its width on paper, when it has them.
#[derive(Clone, Debug, Default, PartialEq)]
struct ColumnBorders {
    heading_style: Option<String>,
    cell_style: Option<String>,
    pen: Option<Pen>,
    weight_mm: Option<f64>,
}

impl ColumnBorders {
    /// Whether `zone`'s lines have a style, pen or width of the column's own replacing the table's rules.
    fn overridden(&self, zone: BorderZone) -> bool {
        match zone {
            BorderZone::Heading => self.heading_style.is_some() || self.pen.is_some() || self.weight_mm.is_some(),
            BorderZone::Cells => self.cell_style.is_some() || self.pen.is_some() || self.weight_mm.is_some(),
            BorderZone::Boundary => {
                self.heading_style.is_some() || self.cell_style.is_some() || self.pen.is_some() || self.weight_mm.is_some()
            }
        }
    }
}

/// Schedule `sc`, laid out as sheet `on` has it.
fn table_of(m: &Model, view: Option<Id>, sc: &Schedule, on: Option<Id>) -> Table {
    table_as(m, view, sc, on, &placing::Placing::default())
}

/// [`table_of`], its columns as wide together as `placing` says. Its title and headings are there whatever it says.
fn table_as(m: &Model, view: Option<Id>, sc: &Schedule, on: Option<Id>, placing: &placing::Placing) -> Table {
    let empty = schedule::Table::default();
    let kept = schedule::table_kept_on(m, view, sc, on).ok();
    let t = kept.as_deref().unwrap_or(&empty);
    let base = sc.text_type.as_ref().and_then(|n| m.text_types.get(n).cloned());
    let app = &sc.appearance;
    let typed = |name: Option<&String>| -> Option<crate::text::TextType> { name.and_then(|n| m.text_types.get(n).cloned()) };
    let zone_heading = typed(app.heading.text_type.as_ref());
    let zone_cell = typed(app.cell.text_type.as_ref());
    let zone_total = typed(app.total.text_type.as_ref());
    let title_tt = typed(app.title.text_type.as_ref()).or_else(|| base.clone());
    let title = schedule::in_case(&sc.name, app.title.case.unwrap_or_default());
    let title_face = zone_face(title_tt.as_ref(), schedule::Zone::Title, &app.title);
    let heading_faces: Vec<ZoneFace> = t
        .columns
        .iter()
        .map(|c| {
            let tt = typed(c.heading_text_type.as_ref()).or_else(|| zone_heading.clone()).or_else(|| base.clone());
            zone_face(tt.as_ref(), schedule::Zone::Heading, &app.heading)
        })
        .collect();
    let cell_faces: Vec<ZoneFace> = t
        .columns
        .iter()
        .map(|c| {
            let tt = typed(c.cell_text_type.as_ref()).or_else(|| zone_cell.clone()).or_else(|| base.clone());
            zone_face(tt.as_ref(), schedule::Zone::Cell, &app.cell)
        })
        .collect();
    let total_faces: Vec<ZoneFace> = t
        .columns
        .iter()
        .map(|c| {
            let tt = zone_total.clone().or_else(|| typed(c.cell_text_type.as_ref())).or_else(|| zone_cell.clone()).or_else(|| base.clone());
            zone_face(tt.as_ref(), schedule::Zone::Total, &app.total)
        })
        .collect();
    let suppress = sc.suppress_zero;
    let show_units = true;
    let show_raw = |c: &schedule::Column, format: Option<&schedule::FieldFormat>, v: &serde_json::Value| -> String {
        // A field with no value comes out as zero in some categories; `suppress_zero` leaves the cell empty.
        if suppress && v.as_f64() == Some(0.0) {
            return String::new();
        }
        let s = schedule::shown_formatted(
            schedule::Show {
                units: m.units,
                display: &m.display,
                decimals: m.decimals,
                show_units,
                signs: m.signs.clone(),
                rounding: m.rounding,
            },
            c.kind,
            format,
            v,
        );
        if v.is_boolean() { m.language.word(&s).to_string() } else { s }
    };
    let said = |c: &schedule::Column, v: &serde_json::Value| {
        if let Some(text) = schedule::stand_in(c, v) {
            return text.to_string();
        }
        let text = schedule::affixed(c.prefix.as_deref(), c.suffix.as_deref(), show_raw(c, c.format.as_ref(), v));
        schedule::in_case(&text, c.cell_case)
    };
    let said_total = |c: &schedule::Column, v: &serde_json::Value| {
        // A column with no total has none to stand for.
        if let Some(text) = schedule::stand_in(c, v).filter(|_| v.is_number()) {
            return text.to_string();
        }
        let raw = show_raw(c, c.total_format.as_ref().or(c.format.as_ref()), v);
        // A label isn't a sum: it takes no prefix.
        let text = if v.is_string() { raw } else { schedule::affixed(c.total_prefix.as_deref(), c.total_suffix.as_deref(), raw) };
        schedule::in_case(&text, c.total_case)
    };
    let mut rows: Vec<Vec<String>> = t.rows.iter().map(|r| r.iter().zip(&t.columns).map(|(v, c)| said(c, v)).collect()).collect();
    let mut photos: BTreeMap<(usize, usize), crate::texture::Picture> = BTreeMap::new();
    for (i, c) in t.columns.iter().enumerate().filter(|(_, c)| c.kind == schedule::Kind::Image) {
        for (j, (row, ids)) in rows.iter_mut().zip(&t.ids).enumerate() {
            if let (Some(text), Some((_, picture))) = (row.get_mut(i), crate::photos::of_row(m, ids, &c.field)) {
                text.clear();
                photos.insert((j, i), picture.clone());
            }
        }
    }
    if let Some(totals) = &t.totals {
        let mut row: Vec<String> = totals.iter().zip(&t.columns).map(|(v, c)| said_total(c, v)).collect();
        if let Some(first) = row.first_mut().filter(|f| f.is_empty()) {
            let count = t.ids.iter().map(Vec::len).sum();
            let label = schedule::total_label(sc, count, &|w| m.language.word(w).to_string());
            let total_case = t.columns.first().map_or_else(|| app.zone_case(schedule::Zone::Total), |c| c.total_case);
            *first = schedule::in_case(&label, total_case);
        }
        rows.push(row);
    }
    let dress = schedule::overrides::Dress::of(m, sc, schedule::overrides::On::Sheet);
    let types: BTreeMap<String, crate::text::TextType> =
        sc.overrides.iter().filter_map(|o| o.text_type.as_ref()).filter_map(|n| Some((n.clone(), m.text_types.get(n)?.clone()))).collect();
    let mut looks: Vec<Vec<schedule::CellLook>> =
        t.rows.iter().chain(t.totals.iter()).enumerate().map(|(j, row)| dress.row(t, j, row)).collect();
    schedule::snapshot::mark(m, view, sc, t, &mut looks);
    let mut kinds: Vec<Reading> = (0..t.rows.len()).map(Reading::Cells).collect();
    if !t.bands.is_empty() {
        // The groups' headings and footers take their places between the rows.
        let (mut plain, mut dressed) = (std::mem::take(&mut rows).into_iter(), std::mem::take(&mut looks).into_iter());
        let mut pictures = std::mem::take(&mut photos);
        kinds.clear();
        for line in t.lines() {
            match line {
                schedule::groups::Line::Row(r) => {
                    let j = rows.len();
                    for ((_, i), p) in pictures.extract_if((r, 0)..=(r, usize::MAX), |_, _| true) {
                        photos.insert((j, i), p);
                    }
                    rows.extend(plain.next());
                    looks.extend(dressed.next());
                    kinds.push(Reading::Cells(r));
                }
                schedule::groups::Line::Band(b) => {
                    let Some(band) = t.bands.get(b) else { continue };
                    let n = t.columns.len();
                    let mut cells = vec![String::new(); n];
                    let says = schedule::groups::said(m, band);
                    let look = schedule::CellLook { bold: band.within.as_ref().is_some_and(|w| w.heading), ..Default::default() };
                    if let Some(w) = &band.within {
                        for (text, v) in cells.iter_mut().zip(&band.cells) {
                            *text = v.as_str().unwrap_or_default().to_string();
                        }
                        kinds.push(Reading::Within { heading: w.heading });
                    } else if band.blank {
                        kinds.push(Reading::Blank);
                    } else if band.footer {
                        for ((text, c), v) in cells.iter_mut().zip(&t.columns).zip(&band.cells) {
                            *text = said_total(c, v);
                        }
                        let from = band.cells.iter().position(serde_json::Value::is_null).unwrap_or(n);
                        let to = (from..n).find(|i| band.cells.get(*i).is_some_and(|v| !v.is_null())).unwrap_or(n);
                        if let Some(text) = cells.get_mut(from) {
                            *text = schedule::in_case(&says, app.zone_case(schedule::Zone::Total));
                        }
                        kinds.push(Reading::Closes { from, to });
                    } else {
                        if let Some(text) = cells.first_mut() {
                            *text = schedule::in_case(&says, app.zone_case(schedule::Zone::Heading));
                        }
                        kinds.push(Reading::Opens { level: band.level });
                    }
                    rows.push(cells);
                    looks.push(vec![look; n]);
                }
            }
        }
        rows.extend(plain);
        looks.extend(dressed);
    }
    if t.totals.is_some() {
        kinds.push(Reading::Totals);
    }
    // Columns side by side with the same heading over theirs share it.
    let mut over: Vec<(usize, usize, String)> = Vec::new();
    for (i, c) in t.columns.iter().enumerate() {
        let Some(text) = c.over.as_deref().map(|o| schedule::in_case(m.language.word(o), app.zone_case(schedule::Zone::Heading))) else {
            continue;
        };
        match over.last_mut() {
            Some((_, to, last)) if *to == i && *last == text => *to = i + 1,
            _ => over.push((i, i + 1, text)),
        }
    }
    let mut headings: Vec<String> = t
        .columns
        .iter()
        .map(|c| {
            let column = schedule::Column { heading: schedule::belongs::said(&c.heading, |w| m.language.word(w).to_string()), ..c.clone() };
            let show = schedule::unit_show(&m.display, show_units, c.kind, c.format.as_ref());
            schedule::heading_shown(m.units, &m.display, show, c.heading_case, &column)
        })
        .collect();
    let alignments: Vec<schedule::Alignment> = t.columns.iter().map(|c| c.alignment).collect();
    let cell_orientations: Vec<schedule::HeadingOrientation> = t.columns.iter().map(|c| c.cell_orientation).collect();
    let cell_verticals: Vec<schedule::VerticalAlignment> = t.columns.iter().map(|c| c.vertical_alignment).collect();
    let heading_alignments: Vec<schedule::Alignment> = t.columns.iter().map(|c| c.heading_alignment).collect();
    let orientations: Vec<schedule::HeadingOrientation> = t.columns.iter().map(|c| c.heading_orientation).collect();
    let heading_verticals: Vec<schedule::VerticalAlignment> = t.columns.iter().map(|c| c.heading_vertical_alignment).collect();
    let total_alignments: Vec<schedule::Alignment> = t.columns.iter().map(|c| c.total_alignment).collect();
    let total_orientations: Vec<schedule::HeadingOrientation> = t.columns.iter().map(|c| c.total_orientation).collect();
    let total_verticals: Vec<schedule::VerticalAlignment> = t.columns.iter().map(|c| c.total_vertical_alignment).collect();
    let pad_x = app.cell_padding_mm.map(|mm| (mm * DENSITY) as f32).unwrap_or(PAD);
    let pad_y = app.cell_padding_mm.map(|mm| (mm * DENSITY) as f32).unwrap_or(PAD / 2.0);
    let side = sc.layout.headings;
    let told = placing.width_mm.map(|mm| (mm * DENSITY) as f32);
    let fit = told.filter(|_| side == schedule::layout::Side::Top);
    let wrap = (app.wrap.unwrap_or(false) || fit.is_some()) && side == schedule::layout::Side::Top;
    let vertical_align = app.vertical_alignment.unwrap_or_default();
    let columns = t.columns.len();
    let kind = |j: usize| kinds.get(j).copied().unwrap_or(Reading::Totals);
    // The face row `j` is lettered in at column `i`; a group's heading, as the headings are.
    let face_of = |j: usize, i: usize| match kind(j) {
        Reading::Opens { .. } => heading_faces.get(i),
        k if k.sums() => total_faces.get(i),
        _ => cell_faces.get(i),
    };
    let own = |j: usize, i: usize| looks.get(j).and_then(|l| l.get(i));
    // What stands across several columns, which no one of them is widened for.
    let stands_across = |j: usize, i: usize| kind(j).across(columns).is_some_and(|(from, _)| from == i);
    // A column's own width on paper, else fitted to its heading (horizontal) and its widest cell; a turned heading fits its
    // column's lettering height alone.
    let mut widths: Vec<f32> = (0..t.columns.len())
        .map(|i| {
            if let Some(mm) = t.columns[i].width_mm {
                return (mm * DENSITY) as f32;
            }
            let (heading_face, cell_face) = (&heading_faces[i], &cell_faces[i]);
            let vertical = orientations.get(i) == Some(&schedule::HeadingOrientation::Vertical);
            let heading = if vertical { 0.0 } else { headings.get(i).map_or(0.0, |h| heading_face.measure(h)) };
            let mut widest = heading;
            for (j, row) in rows.iter().enumerate().filter(|(j, _)| !stands_across(*j, i)) {
                if let (Some(text), Some(face)) = (row.get(i), face_of(j, i)) {
                    widest = widest.max(face.typed(&types, own(j, i)).measure(text));
                }
            }
            let narrowest = if vertical { 2.0 * pad_x + cell_face.text_height() } else { 0.0 };
            let narrowest = if photos.keys().any(|(_, k)| *k == i) { PHOTO.0.max(narrowest) } else { narrowest };
            widest.max(narrowest) + 2.0 * pad_x
        })
        .collect();
    // Columns too narrow together for what stands across them: the last of them fitted to its contents makes the room.
    let mut across: Vec<(usize, usize, f32)> =
        over.iter().filter_map(|(from, to, text)| Some((*from, *to, heading_faces.get(*from)?.measure(text)))).collect();
    for (j, row) in rows.iter().enumerate() {
        let k = kind(j);
        if let Some((from, to)) = k.across(columns)
            && let (Some(text), Some(face)) = (row.get(from), face_of(j, from))
        {
            let inset = if let Reading::Opens { level } = k { INDENT * level as f32 } else { 0.0 };
            across.push((from, to, face.with_look(&HEADED).measure(text) + inset));
        }
    }
    for (from, to, wide) in across {
        let short = wide + 2.0 * pad_x - widths.get(from..to).unwrap_or_default().iter().sum::<f32>();
        let free = (from..to).rev().find(|i| t.columns.get(*i).is_some_and(|c| c.width_mm.is_none()));
        if let Some(w) = free.and_then(|i| widths.get_mut(i)).filter(|_| short > 0.0) {
            *w += short;
        }
    }
    // Told how wide to be together, they keep to their shares of it.
    if let Some(fit) = fit {
        let all: f32 = widths.iter().sum();
        widths.iter_mut().for_each(|w| *w *= fit / all.max(1.0));
    }
    // With wrapping, text in a column of its own width breaks at spaces to fit its inner width.
    if wrap {
        for (i, width) in widths.iter().enumerate() {
            if fit.is_none() && t.columns.get(i).is_none_or(|c| c.width_mm.is_none()) {
                continue;
            }
            let inner = (*width - 2.0 * pad_x).max(1.0);
            if orientations.get(i) != Some(&schedule::HeadingOrientation::Vertical)
                && let Some(text) = headings.get_mut(i)
            {
                *text = wrap_text(&heading_faces[i], text, inner);
            }
            for (j, row) in rows.iter_mut().enumerate().filter(|(j, _)| !stands_across(*j, i)) {
                if let (Some(text), Some(face)) = (row.get_mut(i), face_of(j, i)) {
                    *text = wrap_text(&face.typed(&types, own(j, i)), text, inner);
                }
            }
        }
    }
    // Heights: a base row grows for its lettering (and wrapped lines), its own height at least as tall; headings also hold a
    // turned heading's width written across; the title can be left out.
    let auto_row = |face: &ZoneFace| ROW.max(face.text_height() + 2.0 * pad_y);
    let row = cell_faces.iter().map(auto_row).fold(ROW, f32::max);
    let total_auto = total_faces.iter().map(auto_row).fold(row, f32::max);
    let heading_auto = heading_faces.iter().map(auto_row).fold(ROW, f32::max);
    let mut heading_h = 0.0f32;
    let mut turned = 0.0f32;
    let mut any_turned = false;
    for (i, text) in headings.iter().enumerate() {
        let Some(face) = heading_faces.get(i) else { continue };
        let text = text.as_str();
        if orientations.get(i) == Some(&schedule::HeadingOrientation::Vertical) {
            any_turned = true;
            turned = turned.max(face.measure(text));
        } else {
            heading_h = heading_h.max(face.block_height(text));
        }
    }
    let head_min = row.max(heading_auto).max(heading_h + 2.0 * pad_y).max(if any_turned { turned + 2.0 * pad_x } else { 0.0 });
    let over_h = over.iter().filter_map(|(i, ..)| heading_faces.get(*i)).map(auto_row).fold(0.0f32, f32::max);
    let head = over_h
        + app.heading_height_mm.map(|mm| (mm * DENSITY) as f32).unwrap_or(head_min).max(heading_h + 2.0 * pad_y).max(if any_turned {
            turned + 2.0 * pad_x
        } else {
            0.0
        });
    let title_visible = app.title_visible.unwrap_or(true);
    let title_turned = app.title.orientation.unwrap_or_default() == schedule::HeadingOrientation::Vertical;
    let title_row = if title_visible {
        // A turned title runs along the row, so the row grows to its length (and its width is the lettering's height),
        // keeping the title and its frame contour round the text.
        let needed = if title_turned { title_face.measure(&title) + 2.0 * pad_y } else { title_face.text_height() + 2.0 * pad_y };
        let auto = TITLE_ROW.max(needed);
        app.title_height_mm.map(|mm| (mm * DENSITY) as f32).unwrap_or(auto).max(needed)
    } else {
        0.0
    };
    let lines: Vec<(String, ZoneFace, schedule::Alignment, f32)> = sc
        .title_lines
        .iter()
        .map(|l| {
            let mut face = cell_faces.first().unwrap_or(&title_face).clone();
            if let Some(tt) = l.text_type.as_ref().and_then(|n| m.text_types.get(n)) {
                (face.px, face.color, face.bold, face.tt) = ((tt.size * DENSITY) as f32, rgb(tt.color), false, Some(tt.clone()));
            }
            face.background = l.background.map(rgb);
            let needed = face.text_height() + 2.0 * pad_y;
            let height = l.height_mm.map_or(ROW, |mm| (mm * DENSITY) as f32).max(needed);
            (schedule::titles::said(m, &l.text), face, l.alignment.unwrap_or_default(), height)
        })
        .collect();
    let title_row = title_row + lines.iter().map(|l| l.3).sum::<f32>();
    let mut row_heights = Vec::with_capacity(rows.len());
    for (j, cells) in rows.iter().enumerate() {
        let is_total = kind(j).sums();
        let content = cells
            .iter()
            .enumerate()
            .filter_map(|(i, text)| Some(face_of(j, i)?.typed(&types, own(j, i)).block_height(text)))
            .fold(0.0f32, f32::max)
            + 2.0 * pad_y;
        let set = if let Reading::Cells(r) = kind(j) { dress.height(t, r) } else { None };
        let base = if let Some(mm) = set {
            (mm * DENSITY) as f32
        } else if is_total {
            app.total_height_mm.map(|mm| (mm * DENSITY) as f32).unwrap_or(total_auto)
        } else {
            let shows_one = photos.range((j, 0)..=(j, usize::MAX)).next().is_some();
            app.row_height_mm.map(|mm| (mm * DENSITY) as f32).unwrap_or(if shows_one { row.max(PHOTO.1 + 2.0 * pad_y) } else { row })
        };
        row_heights.push(base.max(content).max(1.0));
    }
    let own_sizes = (0..rows.len())
        .map(|j| if let Reading::Cells(r) = kind(j) { dress.height(t, r).map(|mm| (mm * DENSITY) as f32) } else { None })
        .collect();
    let laid = Table {
        title,
        headings,
        rows,
        photos,
        widths,
        alignments,
        cell_orientations,
        cell_verticals,
        heading_alignments,
        orientations,
        heading_verticals,
        total_alignments,
        total_orientations,
        total_verticals,
        kinds,
        over,
        over_h,
        lettering: base,
        title_face,
        heading_faces,
        cell_faces,
        total_faces,
        column_borders: t
            .columns
            .iter()
            .map(|c| ColumnBorders {
                heading_style: c.heading_border_line_style.clone(),
                cell_style: c.cell_border_line_style.clone(),
                pen: c.border_pen,
                weight_mm: c.border_weight_mm,
            })
            .collect(),
        title_visible,
        title_alignment: app.title.alignment.or(app.title_alignment).unwrap_or(schedule::Alignment::Center),
        title_orientation: app.title.orientation.unwrap_or_default(),
        row,
        head,
        title_row,
        row_heights,
        pad_x,
        pad_y,
        title_vertical: app.title.vertical_alignment.unwrap_or(vertical_align),
        stripe: app.stripe.map(rgb),
        stripe_other: app.stripe_other.map(rgb),
        looks,
        types,
        lines,
        rules: app.rules.clone(),
        border_pen: sc.border_pen,
        border_line_style: sc.border_line_style.clone(),
        border_weight_mm: sc.border_weight_mm,
        side,
        column: sc.layout.column_mm.map(|mm| (mm * DENSITY) as f32),
        own_sizes,
        heading_size: app.heading_height_mm.map(|mm| (mm * DENSITY) as f32),
    };
    if side == schedule::layout::Side::Top {
        return laid;
    }
    let all = told.map(|w| (w, placing.headings != Some(false)));
    aside::fitted(laid, app.wrap.unwrap_or(false) || all.is_some(), app.row_height_mm, all)
}

/// The room a photo has in a column and a row of no size of their own, px: 30 by 25 mm.
const PHOTO: (f32, f32) = (30.0 * DENSITY as f32, 25.0 * DENSITY as f32);

/// Picture `p` in the cell of `[left, top, width, height]`, whole and in proportion, as large as fits inside `pad`, standing in
/// what is left over as its column's alignments say.
fn photo(
    d: &mut Drawing,
    p: &crate::texture::Picture,
    [left, top, width, height]: [f32; 4],
    (pad, across, down): (f32, schedule::Alignment, schedule::VerticalAlignment),
) {
    let (w, h) = p.size();
    let (w, h) = (w as f32, h as f32);
    let fit = ((width - 2.0 * pad) / w).min((height - 2.0 * pad) / h);
    let (w, h) = ((w * fit).round(), (h * fit).round());
    if !(w >= 1.0 && h >= 1.0 && w <= 8192.0 && h <= 8192.0) {
        return;
    }
    let x = match across {
        schedule::Alignment::Left => left + pad,
        schedule::Alignment::Center => left + (width - w) / 2.0,
        schedule::Alignment::Right => left + width - pad - w,
    };
    let y = match down {
        schedule::VerticalAlignment::Top => top + pad,
        schedule::VerticalAlignment::Middle => top + (height - h) / 2.0,
        schedule::VerticalAlignment::Bottom => top + height - pad - h,
    };
    d.push(Prim::Image {
        at: (x.round(), y.round()),
        width: w as u32,
        height: h as u32,
        rgba: p.rgba(w as u32, h as u32),
        ink: false,
        angle: 0.0,
        full: Some(render::Full::whole(p.clone())),
    });
}

fn table_size(t: &Table) -> (u32, u32) {
    // With the headings down a side, `widths` are the fields' heights and `row_heights` the elements' widths.
    let turned = t.side != schedule::layout::Side::Top;
    let columns: f32 = if turned { t.head + t.row_heights.iter().sum::<f32>() } else { t.widths.iter().sum() };
    let title_span = if t.title_orientation == schedule::HeadingOrientation::Vertical {
        t.title_face.text_height()
    } else {
        t.title_face.measure(&t.title)
    };
    let width = if t.title_visible { columns.max(2.0 * t.pad_x + title_span) } else { columns };
    let width = t.lines.iter().map(|(text, face, _, _)| 2.0 * t.pad_x + face.measure(text)).fold(width, f32::max);
    let height = t.title_row + if turned { t.widths.iter().sum::<f32>() } else { t.head + t.row_heights.iter().sum::<f32>() };
    (width.ceil().max(1.0) as u32, height.ceil().max(1.0) as u32)
}

#[allow(clippy::too_many_arguments)]
fn draw_line(
    d: &mut Drawing,
    m: &Model,
    t: &Table,
    pts: Vec<(f32, f32)>,
    closed: bool,
    style_name: Option<&str>,
    pen: Option<Pen>,
    color: Option<[u8; 3]>,
    weight_mm: Option<f64>,
    default_pen: Pen,
) {
    let weight = weight_mm.or(t.border_weight_mm);
    if let Some(st) = style_name.and_then(|n| m.line_styles.get(n)) {
        if let Some(mm) = weight {
            let color = rgb(st.color);
            let dash = st.pattern.as_deref().and_then(|p| m.line_patterns.get(p)).and_then(|p| p.dash(DENSITY as f32 * d.paper()));
            d.push(Prim::Line { pts, width: (mm * DENSITY) as f32 * d.paper(), color, dash, closed });
        } else {
            d.styled(m, st, pts, closed);
        }
        return;
    }
    let color = color.map_or(INK, rgb);
    if let Some(mm) = weight {
        d.push(Prim::Line { pts, width: (mm * DENSITY) as f32 * d.paper(), color, dash: None, closed });
    } else {
        let pen = pen.or(t.border_pen).unwrap_or(default_pen);
        d.stroke(pts, pen, color, None, closed);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_rule(
    d: &mut Drawing,
    m: &Model,
    t: &Table,
    rule: &schedule::Rule,
    default_pen: Pen,
    default_on: bool,
    pts: Vec<(f32, f32)>,
    closed: bool,
) {
    if !rule.shown(default_on) {
        return;
    }
    draw_line(
        d,
        m,
        t,
        pts,
        closed,
        rule.line_style.as_deref().or(t.border_line_style.as_deref()),
        rule.pen,
        rule.color,
        rule.weight_mm,
        default_pen,
    );
}

/// Schedule `sc` as a ruled table from its top left corner at `(x, y)` px: its title, then its
/// headings and its rows, a column each, its totals under a heavier rule.
fn table(d: &mut Drawing, m: &Model, view: Option<Id>, sc: &Schedule, on: Option<Id>, at: (f32, f32)) {
    let t = table_of(m, view, sc, on);
    if t.rows.is_empty() {
        note_empty(d, m, sc, on);
    }
    draw_table(d, m, &t, at);
}

/// Notes why schedule `sc` on sheet `on` lists nothing, where it lists what plans show and they show nothing of it.
fn note_empty(d: &mut Drawing, m: &Model, sc: &Schedule, on: Option<Id>) {
    if let Some(note) = schedule::nothing_shown(m, sc, on)
        && d.notes.len() < 32
        && !d.notes.contains(&note)
    {
        d.notes.push(note);
    }
}

/// Table `t`, laid out, from its top left corner at `(x, y)` px.
fn draw_table(d: &mut Drawing, m: &Model, t: &Table, (x, y): (f32, f32)) {
    if t.side != schedule::layout::Side::Top {
        return aside::draw(d, m, t, (x, y));
    }
    let (w, h) = table_size(t);
    // On whole pixels, so its rules come out crisp.
    let (x, y, w, h) = (x.round(), y.round(), w as f32, h as f32);
    let fill = |d: &mut Drawing, x0: f32, y0: f32, x1: f32, y1: f32, color: Rgb| {
        d.push(Prim::Fill { rings: vec![vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)]], color });
    };
    let top = y + t.title_row;
    let head_bottom = top + t.head;
    let mut row_tops = Vec::with_capacity(t.row_heights.len());
    let mut cursor = head_bottom;
    for height in &t.row_heights {
        row_tops.push(cursor);
        cursor += *height;
    }
    let n = t.widths.len();
    let mut col_lefts = Vec::with_capacity(n);
    let mut cl = x;
    for width in &t.widths {
        col_lefts.push(cl);
        cl += *width;
    }
    // Columns with a border style (or legacy border/width) of their own replace the table's lines on their own stretches:
    // heading lines with the heading's style and cell lines with the cells'. The table's rules are drawn only over the
    // remaining stretches, so no line is drawn twice on top of another.
    let heading_over: Vec<bool> = t.column_borders.iter().map(|b| b.overridden(BorderZone::Heading)).collect();
    let cell_over: Vec<bool> = t.column_borders.iter().map(|b| b.overridden(BorderZone::Cells)).collect();
    let boundary_over: Vec<bool> = t.column_borders.iter().map(|b| b.overridden(BorderZone::Boundary)).collect();
    let draw_hspans = |d: &mut Drawing, rule: &schedule::Rule, default_pen: Pen, default_on: bool, y0: f32, over: &[bool]| {
        if !rule.shown(default_on) {
            return;
        }
        let mut cursor = x;
        for (i, width) in t.widths.iter().copied().enumerate() {
            if !over.get(i).copied().unwrap_or(false) {
                continue;
            }
            let a = col_lefts[i];
            let b = a + width;
            if a > cursor + 0.01 {
                draw_rule(d, m, t, rule, default_pen, default_on, vec![(cursor, y0), (a, y0)], false);
            }
            cursor = cursor.max(b);
        }
        if cursor < x + w - 0.01 {
            draw_rule(d, m, t, rule, default_pen, default_on, vec![(cursor, y0), (x + w, y0)], false);
        }
    };
    // A contour side is already known to be shown (its own edge switch or rule decided it), so this draws it in the
    // rule's style without asking `rule.visible` again.
    let draw_rule_styled = |d: &mut Drawing, rule: &schedule::Rule, default_pen: Pen, pts: Vec<(f32, f32)>, closed: bool| {
        draw_line(
            d,
            m,
            t,
            pts,
            closed,
            rule.line_style.as_deref().or(t.border_line_style.as_deref()),
            rule.pen,
            rule.color,
            rule.weight_mm,
            default_pen,
        );
    };
    let draw_hspans_styled = |d: &mut Drawing, rule: &schedule::Rule, default_pen: Pen, y0: f32, over: &[bool]| {
        let mut cursor = x;
        for (i, width) in t.widths.iter().copied().enumerate() {
            if !over.get(i).copied().unwrap_or(false) {
                continue;
            }
            let a = col_lefts[i];
            let b = a + width;
            if a > cursor + 0.01 {
                draw_rule_styled(d, rule, default_pen, vec![(cursor, y0), (a, y0)], false);
            }
            cursor = cursor.max(b);
        }
        if cursor < x + w - 0.01 {
            draw_rule_styled(d, rule, default_pen, vec![(cursor, y0), (x + w, y0)], false);
        }
    };
    let column_line = |d: &mut Drawing, i: usize, pts: Vec<(f32, f32)>, closed: bool, zone: BorderZone| {
        let Some(b) = t.column_borders.get(i) else { return };
        let style = match zone {
            BorderZone::Heading => b.heading_style.as_deref(),
            BorderZone::Cells => b.cell_style.as_deref(),
            BorderZone::Boundary => b.heading_style.as_deref().or(b.cell_style.as_deref()),
        };
        draw_line(d, m, t, pts, closed, style, b.pen, None, b.weight_mm, Pen::FINE);
    };
    // The title's own row ends where the lines under it begin.
    let title_end = top - t.lines.iter().map(|l| l.3).sum::<f32>();
    // Fills first, behind all rules and lettering: zone backgrounds, then a stripe on every other body row, then any
    // conditional background cell by cell.
    if t.title_visible
        && let Some(bg) = t.title_face.background
    {
        fill(d, x, y, x + w, title_end, bg);
    }
    if !t.headings.is_empty() {
        let mut left = x;
        for (i, _) in t.headings.iter().enumerate() {
            let cw = t.widths.get(i).copied().unwrap_or(0.0);
            if let Some(bg) = t.heading_faces.get(i).and_then(|f| f.background) {
                fill(d, left, top, left + cw, head_bottom, bg);
            }
            left += cw;
        }
    }
    for (j, row) in t.rows.iter().enumerate() {
        let row_top = row_tops[j];
        let row_h = t.row_heights[j];
        let kind = t.kinds.get(j).copied().unwrap_or(Reading::Totals);
        let stripe = if let Reading::Cells(r) = kind { if r % 2 == 1 { t.stripe } else { t.stripe_other } } else { None };
        let mut left = x;
        for i in 0..row.len() {
            let width = t.widths.get(i).copied().unwrap_or(0.0);
            let face = match kind {
                Reading::Opens { .. } => t.heading_faces.get(i),
                k if k.sums() => t.total_faces.get(i),
                _ => t.cell_faces.get(i),
            };
            let bg = stripe.or_else(|| face.and_then(|f| f.background));
            if let Some(bg) = bg {
                fill(d, left, row_top, left + width, row_top + row_h, bg);
            }
            if let Some(color) = t.looks.get(j).and_then(|l| l.get(i)).and_then(|l| l.background) {
                fill(d, left, row_top, left + width, row_top + row_h, rgb(color));
            }
            left += width;
        }
    }
    // The title and the rule under it; a vertical title turns a quarter turn counter-clockwise like a heading.
    if t.title_visible {
        if t.title_orientation == schedule::HeadingOrientation::Vertical {
            let cap = t.title_face.text_height();
            let tx = match t.title_alignment {
                schedule::Alignment::Left => x + t.pad_x + cap / 2.0,
                schedule::Alignment::Center => x + w / 2.0,
                schedule::Alignment::Right => x + w - t.pad_x - cap / 2.0,
            };
            let along = t.title_face.measure(&t.title);
            let ty = match t.title_vertical {
                schedule::VerticalAlignment::Top => y + t.pad_y + along / 2.0,
                schedule::VerticalAlignment::Bottom => title_end - t.pad_y - along / 2.0,
                schedule::VerticalAlignment::Middle => (y + title_end) / 2.0,
            };
            let center = (tx, ty);
            let start = d.prims.len();
            draw_text(d, &t.title_face, &t.title, center.0, center.1);
            d.rotate_from(start, center, 90.0);
        } else {
            let title_w = t.title_face.measure(&t.title);
            let tx = match t.title_alignment {
                schedule::Alignment::Left => x + t.pad_x + title_w / 2.0,
                schedule::Alignment::Center => x + w / 2.0,
                schedule::Alignment::Right => x + w - t.pad_x - title_w / 2.0,
            };
            let cap = t.title_face.text_height();
            let ty = match t.title_vertical {
                schedule::VerticalAlignment::Top => y + t.pad_y + cap / 2.0,
                schedule::VerticalAlignment::Bottom => title_end - t.pad_y - cap / 2.0,
                schedule::VerticalAlignment::Middle => (y + title_end) / 2.0,
            };
            draw_text(d, &t.title_face, &t.title, tx, ty);
        }
    }
    // The lines under the title, each across the table.
    let mut line_top = title_end;
    for (text, face, alignment, height) in &t.lines {
        if let Some(bg) = face.background {
            fill(d, x, line_top, x + w, line_top + height, bg);
        }
        if line_top > y + 0.01 && t.rules.rows.shown(true) {
            draw_rule_styled(d, &t.rules.rows, Pen::FINE, vec![(x, line_top), (x + w, line_top)], false);
        }
        let (across, middle) = (schedule::HeadingOrientation::Horizontal, schedule::VerticalAlignment::Middle);
        draw_lines(d, face, text, x, w, line_top, *height, *alignment, across, t.pad_x, middle, t.pad_y);
        line_top += height;
    }
    let titled = t.title_visible || !t.lines.is_empty();
    if titled {
        draw_hspans(d, &t.rules.title, Pen::PROJECTION, true, top, &heading_over);
    }
    // Headings: horizontal ones across their cells (wrapped to the column's own width), vertical ones turned a quarter turn
    // counter-clockwise on the paper, so they read from the bottom up.
    if !t.headings.is_empty() {
        let mut left = x;
        for (i, text) in t.headings.iter().enumerate() {
            let width = t.widths.get(i).copied().unwrap_or(0.0);
            let alignment = t.heading_alignments.get(i).copied().unwrap_or_default();
            // Under the heading it shares with those beside it, where it does.
            let under = if t.over.iter().any(|(from, to, _)| (*from..*to).contains(&i)) { t.over_h } else { 0.0 };
            let (top, high) = (top + under, t.head - under);
            let face = t.heading_faces.get(i).unwrap_or(&t.title_face);
            if t.orientations.get(i) == Some(&schedule::HeadingOrientation::Vertical) {
                // After the quarter turn the heading's width on the page is its lettering height, so alignment places
                // that width, not the unturned text's length (which would push Left to the right).
                let cap = face.text_height();
                let cx = match alignment {
                    schedule::Alignment::Left => left + t.pad_x + cap / 2.0,
                    schedule::Alignment::Center => left + width / 2.0,
                    schedule::Alignment::Right => left + width - t.pad_x - cap / 2.0,
                };
                let center = (cx, top + high / 2.0);
                let start = d.prims.len();
                draw_text(d, face, text, center.0, center.1);
                d.rotate_from(start, center, 90.0);
            } else {
                let vertical = t.heading_verticals.get(i).copied().unwrap_or_default();
                draw_lines(
                    d,
                    face,
                    text,
                    left,
                    width,
                    top,
                    high,
                    alignment,
                    schedule::HeadingOrientation::Horizontal,
                    t.pad_x,
                    vertical,
                    t.pad_y,
                );
            }
            left += width;
        }
        for (from, to, text) in &t.over {
            let (Some(left), Some(face)) = (col_lefts.get(*from).copied(), t.heading_faces.get(*from)) else { continue };
            let width = t.widths.get(*from..*to).unwrap_or_default().iter().sum::<f32>();
            let (across, down) = (schedule::HeadingOrientation::Horizontal, schedule::VerticalAlignment::Middle);
            draw_lines(d, face, text, left, width, top, t.over_h, schedule::Alignment::Center, across, t.pad_x, down, t.pad_y);
            let y0 = top + t.over_h;
            draw_rule(d, m, t, &t.rules.columns, Pen::FINE, true, vec![(left, y0), (left + width, y0)], false);
        }
        draw_hspans(d, &t.rules.header, Pen::MEDIUM, true, head_bottom, &boundary_over);
    }
    // Rows and their totals: each cell's text in its column's face with any conditional look.
    for (j, cells) in t.rows.iter().enumerate() {
        let row_top = row_tops[j];
        let row_h = t.row_heights[j];
        let kind = t.kinds.get(j).copied().unwrap_or(Reading::Totals);
        let is_total = kind.sums();
        if j > 0 {
            let (rule, pen) = if kind == Reading::Totals { (&t.rules.totals, Pen::MEDIUM) } else { (&t.rules.rows, Pen::FINE) };
            draw_hspans(d, rule, pen, true, row_top, &cell_over);
        }
        // What stands across several columns; the rest of its row, each under its own.
        let across = kind.across(n);
        if let Some((from, to)) = across
            && let (Some(text), Some(left)) = (cells.get(from), col_lefts.get(from).copied())
        {
            let opens = matches!(kind, Reading::Opens { .. });
            let inset = if let Reading::Opens { level } = kind { INDENT * level as f32 } else { 0.0 };
            let face = if opens { t.heading_faces.get(from) } else { t.total_faces.get(from) }.unwrap_or(&t.title_face).with_look(&HEADED);
            let width = t.widths.get(from..to).unwrap_or_default().iter().sum::<f32>() - inset;
            let (way, down) = (schedule::HeadingOrientation::Horizontal, schedule::VerticalAlignment::Middle);
            draw_lines(d, &face, text, left + inset, width, row_top, row_h, schedule::Alignment::Left, way, t.pad_x, down, t.pad_y);
        }
        let mut left = x;
        for (i, text) in cells.iter().enumerate() {
            let width = t.widths.get(i).copied().unwrap_or(0.0);
            if across.is_some_and(|(from, to)| (from..to).contains(&i)) {
                left += width;
                continue;
            }
            let (alignment, orientation, vertical) = if is_total {
                (
                    t.total_alignments.get(i).copied().unwrap_or_default(),
                    t.total_orientations.get(i).copied().unwrap_or_default(),
                    t.total_verticals.get(i).copied().unwrap_or_default(),
                )
            } else {
                (
                    t.alignments.get(i).copied().unwrap_or_default(),
                    t.cell_orientations.get(i).copied().unwrap_or_default(),
                    t.cell_verticals.get(i).copied().unwrap_or_default(),
                )
            };
            let look = t.looks.get(j).and_then(|l| l.get(i)).cloned().unwrap_or_default();
            let alignment = look.alignment.unwrap_or(alignment);
            let base = if is_total { t.total_faces.get(i) } else { t.cell_faces.get(i) };
            let face = base.unwrap_or(&t.title_face).typed(&t.types, Some(&look)).with_look(&look);
            match t.photos.get(&(j, i)) {
                Some(p) => photo(d, p, [left, row_top, width, row_h], (t.pad_x.min(t.pad_y), alignment, vertical)),
                None => draw_lines(d, &face, text, left, width, row_top, row_h, alignment, orientation, t.pad_x, vertical, t.pad_y),
            }
            left += width;
        }
    }
    // Vertical boundaries: between columns the columns rule (or the style of an adjacent column with its own borders
    // replaces it), the heading's rows in the heading's style and the cells under them in the cells' style; the body's
    // outer edges belong to the frame unless the first/last column owns that part of the edge.
    for k in 0..=n {
        if n == 0 {
            break;
        }
        let bx = if k == 0 { x } else { col_lefts[k - 1] + t.widths[k - 1] };
        for (over, zone, y0, y1) in
            [(&heading_over, BorderZone::Heading, top, head_bottom), (&cell_over, BorderZone::Cells, head_bottom, y + h)]
        {
            if y1 <= y0 + 0.01 {
                continue;
            }
            let over_at = |i: usize| over.get(i).copied().unwrap_or(false);
            let at = if k == 0 {
                over_at(0).then_some(0)
            } else if k == n {
                over_at(n - 1).then_some(n - 1)
            } else if over_at(k) {
                Some(k)
            } else if over_at(k - 1) {
                Some(k - 1)
            } else {
                None
            };
            if let Some(i) = at {
                column_line(d, i, vec![(bx, y0), (bx, y1)], false, zone);
            } else if k > 0 && k < n {
                // Broken where something stands across it.
                let mut from =
                    if zone == BorderZone::Heading && t.over.iter().any(|(a, b, _)| *a < k && k < *b) { y0 + t.over_h } else { y0 };
                if zone == BorderZone::Cells {
                    for (kind, (top, high)) in t.kinds.iter().zip(row_tops.iter().zip(&t.row_heights)) {
                        if kind.across(n).is_some_and(|(a, b)| a < k && k < b) {
                            if *top > from + 0.01 {
                                draw_rule(d, m, t, &t.rules.columns, Pen::FINE, true, vec![(bx, from), (bx, *top)], false);
                            }
                            from = top + high;
                        }
                    }
                }
                if y1 > from + 0.01 {
                    draw_rule(d, m, t, &t.rules.columns, Pen::FINE, true, vec![(bx, from), (bx, y1)], false);
                }
            }
        }
    }
    // The cells whose overrides give them lines of their own.
    for (j, row) in t.looks.iter().enumerate() {
        for (i, border) in row.iter().enumerate().filter_map(|(i, l)| Some((i, l.border.as_deref()?))) {
            let (Some(a), Some(wide), Some(up), Some(tall)) = (col_lefts.get(i), t.widths.get(i), row_tops.get(j), t.row_heights.get(j))
            else {
                continue;
            };
            let (b, low) = (a + wide, up + tall);
            draw_line(d, m, t, vec![(*a, *up), (b, *up), (b, low), (*a, low)], true, Some(border), None, None, None, Pen::FINE);
        }
    }
    // Each column with its own borders draws its heading's horizontal borders (over it and under it) in the heading's
    // style and its cells' (under the heading, between rows and at the bottom) in the cells' style; the table's rules
    // skipped those spans.
    for (i, (&a, &width)) in col_lefts.iter().zip(&t.widths).enumerate() {
        let b = a + width;
        if heading_over.get(i).copied().unwrap_or(false) {
            column_line(d, i, vec![(a, top), (b, top)], false, BorderZone::Heading);
        }
        if boundary_over.get(i).copied().unwrap_or(false) {
            column_line(d, i, vec![(a, head_bottom), (b, head_bottom)], false, BorderZone::Boundary);
        }
        if cell_over.get(i).copied().unwrap_or(false) {
            for y0 in row_tops.iter().skip(1).copied().chain(std::iter::once(y + h)) {
                column_line(d, i, vec![(a, y0), (b, y0)], false, BorderZone::Cells);
            }
        }
    }
    // Two contours: the title's (its top, left and right lines switched by `rules.title_edges`, its bottom the line
    // under the title in `rules.title`, all in the Title rule's style) and the body's below it (its bottom, left and
    // right sides switched by `rules.frame_edges` in the Frame rule's style). The body's top side is the title's bottom
    // line while the title shows, so the Frame has no top side of its own there; without a title it closes the body at
    // the table's top. The title's contour does not follow `rules.frame.visible`; a frame side left `None` follows
    // `rules.frame.visible`, and stretches owned by a column with its own borders skip the contour so only the column's
    // own style is drawn there.
    let base = t.rules.frame.shown(true);
    let edges = &t.rules.title_edges;
    let frame = &t.rules.frame_edges;
    if titled {
        if edges.top_shown() {
            draw_rule_styled(d, &t.rules.title, Pen::PROJECTION, vec![(x, y), (x + w, y)], false);
        }
        if edges.left_shown() {
            draw_rule_styled(d, &t.rules.title, Pen::PROJECTION, vec![(x, y), (x, top)], false);
        }
        if edges.right_shown() {
            draw_rule_styled(d, &t.rules.title, Pen::PROJECTION, vec![(x + w, y), (x + w, top)], false);
        }
    }
    let top_shown = !titled && base;
    let bottom_shown = frame.bottom_shown(base);
    let left_shown = frame.left_shown(base);
    let right_shown = frame.right_shown(base);
    let any_over = heading_over.iter().any(|o| *o) || cell_over.iter().any(|o| *o);
    let first_h = n > 0 && heading_over[0];
    let first_c = n > 0 && cell_over[0];
    let last_h = n > 0 && heading_over[n - 1];
    let last_c = n > 0 && cell_over[n - 1];
    if !any_over && top_shown && bottom_shown && left_shown && right_shown {
        draw_rule_styled(d, &t.rules.frame, Pen::HEAVY, vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h)], true);
    } else {
        if top_shown {
            draw_hspans_styled(d, &t.rules.frame, Pen::HEAVY, y, &heading_over);
        }
        if bottom_shown {
            draw_hspans_styled(d, &t.rules.frame, Pen::HEAVY, y + h, &cell_over);
        }
        let cols_right = col_lefts.last().map_or(x, |l| l + t.widths.last().copied().unwrap_or(0.0));
        let right_over = (cols_right - (x + w)).abs() < 0.5;
        if left_shown {
            if !first_h {
                draw_rule_styled(d, &t.rules.frame, Pen::HEAVY, vec![(x, top), (x, head_bottom)], false);
            }
            if !first_c {
                draw_rule_styled(d, &t.rules.frame, Pen::HEAVY, vec![(x, head_bottom), (x, y + h)], false);
            }
        }
        if right_shown {
            if !(last_h && right_over) {
                draw_rule_styled(d, &t.rules.frame, Pen::HEAVY, vec![(x + w, top), (x + w, head_bottom)], false);
            }
            if !(last_c && right_over) {
                draw_rule_styled(d, &t.rules.frame, Pen::HEAVY, vec![(x + w, head_bottom), (x + w, y + h)], false);
            }
        }
    }
}

/// The scale a title block's `{SCALE}` gives: its views' (`1 : 100`), when they share one, else "AS INDICATED", in `language`.
fn scale_value(views: &[&Viewport], language: Language, units: crate::units::Units) -> String {
    match views.split_first() {
        None => String::new(),
        Some((first, rest)) if rest.iter().all(|v| v.scale == first.scale) => units.scale(first.scale),
        Some(_) => language.word(msg!("AS INDICATED")).into(),
    }
}

/// Sheet `id`'s Scale, as its title block letters it and a sheet list schedules it: its Scale Override when that says
/// anything, else its views' scale (`1 : 100`) when they share one, else "AS INDICATED", in the project's language; nothing
/// for none. Schedules and legends have no scale, and are left out.
pub fn scale_text(m: &Model, id: impl Key) -> String {
    let guid = m.guid(id);
    if let Some(sh) = m.sheet(guid)
        && !sh.scale_override.trim().is_empty()
    {
        return sh.scale_override.clone();
    }
    let scaled: Vec<&Viewport> = m
        .on_sheet(guid)
        .into_iter()
        .filter_map(|v| match m.elements.get(v) {
            Some(Element::Viewport(vp))
                if vp.sheet == guid && !matches!(m.elements.get(vp.view), Some(Element::Schedule(_) | Element::PanelSchedule(_))) =>
            {
                Some(vp)
            }
            _ => None,
        })
        .collect();
    scale_value(&scaled, m.language, m.units)
}

/// The picture `img` of section, elevation or detail `id`, its corner at `(ox, oy)`, over the pictures placed at its back, if any,
/// as [`view_into`] draws them.
fn section_image(
    d: &mut Drawing,
    m: &Model,
    id: crate::ids::Guid,
    view: View,
    mut img: view3d::Image,
    (ox, oy): (f32, f32),
    drawn: &mut Vec<(usize, Id)>,
) {
    if let Some(mut behind) = render::section_behind(m, id, view) {
        img.clear_paper();
        let part = d.part;
        let within = crop_box(m, id, &view);
        let caps = behind.take_caps();
        for (((prim, owner), p), cap) in behind.prims.into_iter().zip(behind.owners).zip(behind.parts).zip(caps) {
            d.part(p);
            // Cut to the view's crop as its own picture is, so neither hides what is beside it.
            for piece in within.map_or_else(|| vec![prim.clone()], |[lo, hi]| prim.clone().cropped(lo, hi)) {
                if let Some(owner) = owner {
                    drawn.push((d.prims.len(), owner));
                }
                d.push_capped(piece.moved(ox, oy), cap);
            }
        }
        d.part(part);
    }
    picture_into(d, m, id, &view, img, (ox, oy));
}

/// Each sheet of a file of FORMAT 22 or older given a sheet type: the one of the title block placed on it, made for it and
/// named after the title block's type (`Family: Type` where another family has a type of that name), or the type of no title
/// block for a sheet with none. Its old paper and orientation go: its paper is its title block's.
pub(crate) fn types_of_22(m: &mut Model) {
    use crate::model::{SHEET_TYPE, SheetType, TitleBlockType};
    let sheets: Vec<(Id, Guid)> = m
        .elements
        .iter()
        .filter(|(_, e)| matches!(e, Element::Sheet(sh) if sh.type_name.is_empty()))
        .filter_map(|(id, _)| Some((*id, m.elements.guid(*id)?)))
        .collect();
    if sheets.is_empty() {
        if m.types.sheet.is_empty() {
            m.types.sheet.insert(SHEET_TYPE.into(), SheetType::default());
        }
        return;
    }
    // The title block on each sheet: an annotation of a title block family, at most one a sheet.
    let mut on: BTreeMap<Guid, TitleBlockType> = BTreeMap::new();
    for e in m.elements.values() {
        if let Element::Annotation(a) = e
            && m.families.get(&a.family).is_some_and(|f| f.is_title_block())
        {
            on.entry(a.view).or_insert_with(|| TitleBlockType { family: a.family.clone(), type_name: a.type_name.clone() });
        }
    }
    for (id, guid) in sheets {
        let want = on.get(&guid).cloned();
        let name = match m.types.sheet.iter().find(|(_, t)| t.title_block == want) {
            Some((n, _)) => n.clone(),
            None => {
                let base = match &want {
                    None => SHEET_TYPE.to_string(),
                    Some(t) if !m.types.sheet.contains_key(&t.type_name) => t.type_name.clone(),
                    Some(t) => t.to_string(),
                };
                let mut name = base.clone();
                let mut k = 2;
                while m.types.sheet.contains_key(&name) {
                    name = format!("{base} {k}");
                    k += 1;
                }
                m.types.sheet.insert(name.clone(), SheetType { title_block: want });
                name
            }
        };
        if let Some(Element::Sheet(sh)) = m.elements.get_mut(id) {
            sh.type_name = name;
            (sh.size, sh.orientation, sh.title_block, sh.fields) = (None, None, None, None);
        }
    }
    // Every title block on a sheet beyond its first is gone: a sheet has one, its type's.
    let extra: Vec<Id> = {
        let mut seen = std::collections::BTreeSet::new();
        m.elements
            .iter()
            .filter_map(|(id, e)| match e {
                Element::Annotation(a) if m.families.get(&a.family).is_some_and(|f| f.is_title_block()) && !seen.insert(a.view) => {
                    Some(*id)
                }
                _ => None,
            })
            .collect()
    };
    for id in extra {
        m.elements.remove(id);
    }
}

/// The sheets whose title block isn't their type's after a command ([`keep_title_blocks`]): of the sheets the command changed,
/// or of every sheet when it changed more than elements (sheet types, families).
pub(crate) fn title_blocks_unkept(m: &Model, before: &Model) -> Vec<Id> {
    let sheets: Vec<Id> = match m.changed_since(before) {
        // A sheet changed, or the sheet of a title block changed or taken off.
        crate::ids::Changed::Ids(ids) => ids
            .into_iter()
            .filter_map(|id| match before.elements.get(id).or_else(|| m.elements.get(id)) {
                Some(Element::Annotation(a)) => m.elements.id(a.view),
                _ => m.sheet(id).is_some().then_some(id),
            })
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect(),
        crate::ids::Changed::All => m.sheets(),
    };
    sheets.into_iter().filter(|id| m.sheet(*id).is_some() && title_block_wanted(m, *id).is_some()).collect()
}

/// The title block sheet `id`'s type says it has, when it hasn't it: `Some(None)` for none. None when it has what it should.
fn title_block_wanted(m: &Model, id: Id) -> Option<Option<crate::model::TitleBlockType>> {
    let want = m
        .sheet_type(id)
        .and_then(|(_, t)| t.title_block.clone())
        .filter(|t| m.families.get(&t.family).is_some_and(|f| f.is_title_block() && f.types.contains_key(&t.type_name)));
    let have = m.title_block_on(id).map(|(_, a)| (a.family.as_str(), a.type_name.as_str()));
    (want.as_ref().map(|t| (t.family.as_str(), t.type_name.as_str())) != have).then_some(want)
}

/// Each sheet of `sheets` given its type's title block: placed at its paper's origin where its type has one and it has none,
/// of the family and type its type says (keeping the values of the parameters the new one has too), or taken off where its
/// type has none.
pub(crate) fn keep_title_blocks(m: &mut Model, sheets: &[Id]) {
    for id in sheets {
        keep_title_block(m, *id);
    }
}

/// Sheet `id`'s title block made its type's ([`keep_title_blocks`]). Whether it changed.
pub(crate) fn keep_title_block(m: &mut Model, id: Id) -> bool {
    let Some(guid) = m.elements.guid(id) else { return false };
    let Some(want) = title_block_wanted(m, id) else { return false };
    let had = m.title_block_on(id).map(|(tb, a)| (tb, a.clone()));
    match (want, had) {
        (None, None) => false,
        (None, Some((tb, _))) => {
            m.elements.remove(tb);
            true
        }
        (Some(t), Some((_, a))) if a.family == t.family && a.type_name == t.type_name => false,
        (Some(t), had) => {
            let params = match (&had, m.families.get(&t.family)) {
                (Some((_, a)), Some(f)) => a
                    .params
                    .iter()
                    .filter(|(k, _)| f.parameters.iter().any(|q| q.name == **k))
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect(),
                _ => BTreeMap::new(),
            };
            let a = crate::model::Annotation {
                order: 0,
                view: guid,
                family: t.family,
                type_name: t.type_name,
                at: P2(0.0, 0.0),
                angle: 0.0,
                mirrored: false,
                params,
                end: None,
            };
            match had {
                Some((tb, _)) => {
                    if let Some(e) = m.elements.get_mut(tb) {
                        *e = Element::Annotation(a);
                    }
                }
                None => {
                    m.insert(Element::Annotation(a));
                }
            }
            true
        }
    }
}

/// View `id` drawn into `d` in its frame `view`, whose top left corner is at `(ox, oy)` of `d`: a plan's or a section's lines,
/// a section's and a 3D view's pictures, or a schedule's table; its own title left out (a sheet titles it under the frame).
/// `on` is the sheet it stands on, if any. Whether it takes a title under its frame (a schedule's is its first row); none when it is no view a sheet holds. `drawn`
/// gets the place in `d` of each primitive an element of the view draws, and the element, which `d` doesn't own (a sheet's
/// viewport does). A revision schedule lists the revisions of `on`, the sheet it is on. With `busy`, a 3D view of lines (hidden
/// line, wireframe) is drawn in lines, unless it is one `busy` holds or is found to be.
#[allow(clippy::too_many_arguments)]
fn view_into(
    d: &mut Drawing,
    m: &Model,
    work: &Work,
    scene: &mut Option<(crate::graphics::Plants, view3d::Scene)>,
    id: crate::ids::Guid,
    on: Option<Id>,
    view: View,
    (ox, oy): (f32, f32),
    drawn: &mut Vec<(usize, Id)>,
    projection: Option<(Option<view3d::Image>, Drawing)>,
    busy: Option<&mut Busy>,
) -> Option<bool> {
    let mut inner = match m.elements.get(id) {
        Some(Element::Level(_) | Element::PlanView(_)) => render::draw_at(m, id, view, 1.0),
        Some(Element::Section(_) | Element::Elevation(_) | Element::DetailView(_)) if projection.is_some() => {
            let (background, drawing) = projection?;
            // A scan's points are left in it, which keep their colours: a front end tells it by its part from a picture of lines.
            // Else it is the model's faces, blank over what stands behind them.
            if let Some(background) = background {
                d.part(if blank(&background) { Part::Projection } else { Part::Picture });
                section_image(d, m, id, view, background, (ox, oy), drawn);
                d.part(Part::Projection);
            }
            drawing
        }
        Some(Element::Section(_) | Element::Elevation(_)) => {
            // Its regions keep the ink of this very picture.
            let w = &work.of(m, id);
            let img = render::section_picture_in(m, w, id, view, &[]);
            let drawing = match &img {
                Some(img) => render::section_at_over_in(m, w, id, view, 1.0, img),
                None => render::section_at(m, id, view, 1.0),
            };
            if let Some(img) = img {
                section_image(d, m, id, view, img, (ox, oy), drawn);
            }
            drawing
        }
        // A detail of a plan is drawn as the plan is, cropped to its region.
        Some(Element::DetailView(v)) if v.target.is_none() && m.plan_level(id).is_some() => render::detail_at(m, id, view, 1.0),
        // A detail of a section or an elevation goes over the picture of what lies beyond its fragment.
        Some(Element::DetailView(v)) if v.target.is_none() => {
            let w = &work.of(m, id);
            let img = render::section_picture_in(m, w, id, view, &[]);
            let drawing = match &img {
                Some(img) => render::section_at_over_in(m, w, id, view, 1.0, img),
                None => render::section_at(m, id, view, 1.0),
            };
            if let Some(img) = img {
                section_image(d, m, id, view, img, (ox, oy), drawn);
            }
            drawing
        }
        // A drafting view is its annotation alone, drawn as it is.
        Some(Element::DraftingView(_)) => render::drafting_at(m, id, view, 1.0),
        // Its title is its first row; it has no view title under it.
        Some(Element::Schedule(sc)) => {
            if let Some(g) = &sc.graphic {
                crate::table::draw_at(d, m, &g.table(m), (ox, oy));
            } else {
                table(d, m, m.elements.id(id), sc, on, (ox, oy));
            }
            return Some(false);
        }
        Some(Element::PanelSchedule(ps)) => {
            panel::draw(d, m, ps, (ox, oy));
            return Some(false);
        }
        // Its name and its scale go under it, as any scaled view's do.
        Some(Element::RebarDetail(rd)) => {
            detail::draw(d, m, rd, view.scale, (ox, oy));
            return Some(true);
        }
        Some(Element::ColumnSchedule(cs)) => {
            columns::draw(d, m, cs, view.scale, (ox, oy), drawn);
            return Some(true);
        }
        Some(Element::View3D(v)) => {
            let look = Look::of(m, id);
            let targets = revision_clouds::targets(m, id);
            let shown = match busy {
                None => Arc::new(draw_3d(m, scene, (id, v), view, &look, None, &targets)),
                Some(busy) => busy.drawn(m, id, view, &targets).unwrap_or_else(|| {
                    let shown = Arc::new(draw_3d(m, scene, (id, v), view, &look, Some(&mut *busy), &targets));
                    busy.keep(m, id, view, Arc::clone(&shown));
                    shown
                }),
            };
            if let Some(picture) = &shown.picture {
                d.push(picture.clone().moved(ox, oy));
            }
            for (i, (prim, owner)) in shown.lines.prims.iter().zip(&shown.lines.owners).enumerate() {
                if let Some(owner) = owner {
                    drawn.push((d.prims.len(), *owner));
                }
                d.push_capped(prim.clone().moved(ox, oy), shown.lines.cap(i));
            }
            let cam = &shown.cam;
            let mut inner = Drawing::new(view);
            inner.weights = m.line_weights().at(DENSITY / view.scale);
            // Its dimensions, over it: lines of the sheet's, at paper size.
            for mk in crate::dims3d::marks(m, id, cam, &look, DENSITY) {
                inner.own(Some(mk.owner));
                inner.push(Prim::Line { pts: mk.pts, width: mk.width, color: mk.color, dash: None, closed: false });
            }
            revision_clouds::append_3d(&mut inner, m, id, &shown.cloud_bounds, cam, look.section_box());
            inner
        }
        _ => return None,
    };
    let caps = inner.take_caps();
    for note in inner.notes {
        if d.notes.len() < 32 && !d.notes.contains(&note) {
            d.notes.push(note);
        }
    }
    // All of it, what no element owns too: a hidden door's opening, and what fills a demolished one's. A tag with nothing to say,
    // a question mark in its view, is blank.
    let mut silent: std::collections::BTreeMap<Id, bool> = std::collections::BTreeMap::new();
    for (((prim, owner), part), cap) in inner.prims.into_iter().zip(inner.owners).zip(inner.parts).zip(caps) {
        if let Some(owner) = owner {
            let mut blank = || *silent.entry(owner).or_insert_with(|| crate::tag_spots::silent(m, owner));
            if (part == render::Part::Text || matches!(prim, Prim::Text { .. })) && blank() {
                continue;
            }
            let at = d.prims.len();
            drawn.push((at, owner));
            d.part(part);
            d.push_capped(prim.moved(ox, oy), cap);
            if part == Part::Revision && m.project_cloud(owner).is_some() {
                d.owners[at] = Some(owner);
                // The paper under a viewport is itself pickable; its fill cannot cover the cloud's outline.
                if !d.on_top.contains(&owner) {
                    d.on_top.push(owner);
                }
            }
            continue;
        }
        d.part(part);
        d.push_capped(prim.moved(ox, oy), cap);
    }
    Some(true)
}

/// View `id` on paper of its own at 1 : `scale`, as a sheet would hold it: its frame, [`DENSITY`] px to the paper's mm, with
/// what it shows and its pictures; no title. None when it is no view a sheet holds, or one with nothing to frame.
pub fn draw_view(m: &Model, id: impl Key, scale: f64) -> Option<Drawing> {
    let work = Work::new();
    let view = framing_alone(m, id, scale)?;
    let guid = m.guid(id);
    let (w, h) = (f64::from(view.width), f64::from(view.height));
    let mut d = Drawing::new(View {
        angle: 0.0,
        scale: DENSITY,
        cx: w / DENSITY / 2.0,
        cy: h / DENSITY / 2.0,
        width: view.width,
        height: view.height,
    });
    d.weights = m.line_weights().at(m.units.default_scale());
    let mut scene = None;
    let mut drawn = Vec::new();
    view_into(&mut d, m, &work, &mut scene, guid, None, view, (0.0, 0.0), &mut drawn, None, None)?;
    // Alone, its elements own what they draw.
    for (i, owner) in drawn {
        if let Some(o) = d.owners.get_mut(i) {
            *o = Some(owner);
        }
    }
    d.own(None);
    d.weigh(|_| true);
    Some(d)
}

/// Sheet `id` on its paper: its title block, then each view on it, at its scale and titled.
pub fn draw(m: &Model, id: impl Key) -> Option<Drawing> {
    draw_with_projection(m, id, Edges::Pictured).ok().flatten().map(|(d, _)| d)
}

/// Sheet `id` as the screen shows it, where it is zoomed into: [`draw`], but the edges its sections, elevations and details of them
/// show past their lines, and those of its 3D views in hidden line and wireframe, are lines, sharp at every zoom, and not a
/// picture. A view too busy to trace keeps its picture. `busy`, kept between the drawings of one sheet, remembers it, so it isn't
/// traced in vain after every edit, and holds what its 3D views draw, so an edit of the sheet itself makes none of them again.
pub fn draw_on_screen(m: &Model, id: impl Key, busy: &mut Busy) -> Option<Drawing> {
    let id = m.elements.id(id)?;
    let on: Vec<Guid> = m
        .on_sheet(id)
        .into_iter()
        .filter_map(|id| if let Some(Element::Viewport(v)) = m.elements.get(id) { Some(v.view) } else { None })
        .collect();
    busy.kept.retain(|k| on.contains(&k.view));
    loop {
        let (d, _) = draw_with_projection(m, id, Edges::WhereTheyCan(busy)).ok()??;
        // The busiest view becomes a picture until the rest are few enough; the others are as they were.
        let Some((view, frame)) = busy.heaviest_past_most() else { return Some(d) };
        busy.add(view, frame);
    }
}

/// The most lines the 3D views of one sheet give together, which are drawn again at every step of a pan: past it, a picture is the
/// lighter of the two.
const MOST_LINES: usize = 100_000;

/// The views of a sheet found too busy to trace, each in the frame it was found so in: in another it is tried again. With them,
/// what its 3D views drew last.
#[derive(Clone)]
pub struct Busy {
    views: Vec<BusyView>,
    kept: Vec<Kept3D>,
    most: usize,
}

impl Default for Busy {
    fn default() -> Busy {
        Busy { views: Vec::new(), kept: Vec::new(), most: MOST_LINES }
    }
}

#[derive(Clone, Debug)]
struct BusyView {
    view: Guid,
    frame: View,
    told: bool,
}

/// What a 3D view drew in its frame, but for its dimensions: its picture, if any, and its lines, of the project as it was then.
#[derive(Clone)]
struct Kept3D {
    view: Guid,
    frame: View,
    of: Model,
    drawn: Arc<Drawn3D>,
}

/// See [`Kept3D`].
struct Drawn3D {
    cam: view3d::Camera,
    picture: Option<Prim>,
    lines: Drawing,
    cloud_targets: HashSet<Id>,
    cloud_bounds: revision_clouds::Bounds,
}

/// Whether all that changed from `before` to `after` is what stands on sheets and in 2D views, which no 3D view shows.
fn same_in_3d(before: &Model, after: &Model) -> bool {
    let crate::ids::Changed::Ids(changed) = after.changed_since(before) else { return false };
    let flat = |m: &Model, id: Id| {
        m.elements.get(id).is_none_or(|e| {
            matches!(
                e,
                Element::Viewport(_)
                    | Element::Sheet(_)
                    | Element::Schedule(_)
                    | Element::Text(_)
                    | Element::Table(_)
                    | Element::DetailLine(_)
                    | Element::FilledRegion(_)
            )
        })
    };
    changed.iter().all(|id| flat(before, *id) && flat(after, *id))
}

impl Busy {
    fn holds(&self, view: Guid, frame: View) -> bool {
        self.views.iter().any(|b| b.view == view && b.frame == frame)
    }

    pub(crate) fn add(&mut self, view: Guid, frame: View) {
        let told = self.views.iter().any(|b| b.view == view && b.told);
        self.views.retain(|b| b.view != view);
        self.views.push(BusyView { view, frame, told });
        self.kept.retain(|k| k.view != view);
    }

    /// What 3D view `view` of `m` draws in `frame`, if it was drawn there and nothing it shows has changed since.
    fn drawn(&self, m: &Model, view: Guid, frame: View, targets: &HashSet<Id>) -> Option<Arc<Drawn3D>> {
        self.kept
            .iter()
            .find(|k| k.view == view && k.frame == frame && &k.drawn.cloud_targets == targets && same_in_3d(&k.of, m))
            .map(|k| Arc::clone(&k.drawn))
    }

    /// One that lets a sheet's 3D views have no more than `most` lines.
    #[cfg(test)]
    pub(crate) fn of_most(most: usize) -> Busy {
        Busy { most, ..Busy::default() }
    }

    /// Which drawings of 3D views it holds, by where they are.
    #[cfg(test)]
    pub(crate) fn kept_3d(&self) -> Vec<usize> {
        self.kept.iter().map(|k| Arc::as_ptr(&k.drawn) as usize).collect()
    }

    fn keep(&mut self, m: &Model, view: Guid, frame: View, drawn: Arc<Drawn3D>) {
        self.kept.retain(|k| k.view != view);
        self.kept.push(Kept3D { view, frame, of: m.clone(), drawn });
    }

    /// The 3D view with the most lines, and its frame, where all of them together have more than a sheet's most.
    fn heaviest_past_most(&self) -> Option<(Guid, View)> {
        let lines = |k: &Kept3D| k.drawn.lines.prims.len();
        if self.kept.iter().map(lines).sum::<usize>() <= self.most {
            return None;
        }
        self.kept.iter().max_by_key(|k| lines(k)).map(|k| (k.view, k.frame))
    }

    /// The names of its views not asked for before, for a front end to say once that they are shown as pictures.
    pub fn untold(&mut self, m: &Model) -> Vec<String> {
        let new = |b: &mut BusyView| (!std::mem::replace(&mut b.told, true)).then_some(b.view);
        self.views.iter_mut().filter_map(new).filter_map(|v| m.view_name(v).map(str::to_string)).collect()
    }
}

/// How a sheet draws the edges that show past the lines of its sections and elevations.
pub(crate) enum Edges<'a> {
    /// In a picture.
    Pictured,
    /// As lines, or the sheet fails.
    Traced,
    /// As lines, or in a picture in a view too busy to trace.
    WhereTheyCan(&'a mut Busy),
}

/// What 3D view `v`, `id` of `m`, draws in its frame `view` but for its dimensions: with `busy`, in lines where it is lines on paper
/// and not too busy, which `busy` is told; else a picture. One scene for the sheet's 3D views, made again for one that draws its
/// plants another way.
fn draw_3d(
    m: &Model,
    scene: &mut Option<(crate::graphics::Plants, view3d::Scene)>,
    (id, v): (Guid, &crate::model::View3D),
    view: View,
    look: &Look,
    busy: Option<&mut Busy>,
    targets: &HashSet<Id>,
) -> Drawn3D {
    let cam = revision_view_camera(m, id, v, view.scale, look);
    let plants = v.graphics.plants;
    if scene.as_ref().is_some_and(|(drawn, _)| *drawn != plants) {
        *scene = None;
    }
    let scene = &scene.get_or_insert_with(|| (plants, view3d::Scene::with_plants(m, plants))).1;
    // What its section box cuts, filled.
    let boxed = look.section_box().is_some();
    let caps = if boxed { view3d::CapSource::new(m).caps_in(m, m.elements.id(id), look) } else { view3d::Caps::default() };
    let picture = |img: view3d::Image| Prim::Image {
        at: (0.0, 0.0),
        width: img.width,
        height: img.height,
        rgba: img.rgba,
        ink: false,
        angle: 0.0,
        full: None,
    };
    if let Some(busy) = busy.filter(|b| view3d::view_lines::lined(look) && !b.holds(id, view)) {
        match scene.view_lines(&cam, look, &caps, busy.most) {
            Ok((tones, lines)) => {
                let lines = view_lines(m, view, look, lines);
                let mut cloud_bounds = tones.as_ref().map_or_else(BTreeMap::new, |img| img.visible_bounds(targets));
                if !targets.is_empty() {
                    revision_clouds::drawn(&mut cloud_bounds, &lines, Some(revision_clouds::frame(view)), |id| targets.contains(&id));
                }
                return Drawn3D { cam, picture: tones.map(picture), lines, cloud_targets: targets.clone(), cloud_bounds };
            }
            Err(_) => busy.add(id, view),
        }
    }
    let mut img = scene.render_in(&cam, &[], look);
    img.capped(&cam, &caps, &[], look);
    let cloud_bounds = img.visible_bounds(targets);
    Drawn3D { cam, picture: Some(picture(img)), lines: Drawing::new(view), cloud_targets: targets.clone(), cloud_bounds }
}

pub(crate) fn revision_view_camera(m: &Model, key: Guid, view: &crate::model::View3D, scale: f64, look: &Look) -> view3d::Camera {
    let extra = revision_clouds::revision_points_3d(m, key, look.section_box());
    view3d::camera_with_points(m, view, scale, ROOM * DENSITY, look, &extra)
}

/// Model owners visible in a 3D viewport framed for paper. This pass does not draw tags or read revision numbers.
pub(crate) fn element_cloud_hosts_3d(m: &Model, key: Guid, v: &crate::model::View3D, view: View, targets: &HashSet<Id>) -> BTreeSet<Id> {
    draw_3d(m, &mut None, (key, v), view, &Look::of(m, key), None, targets).cloud_bounds.into_keys().collect()
}

/// `lines` of a 3D view in its frame `view`: the edges in their categories' projection pens, or the weight and pattern `look`
/// gives them, each in the colour its picture has.
fn view_lines(m: &Model, view: View, look: &Look, lines: Vec<view3d::view_lines::ViewLine>) -> Drawing {
    use view3d::view_lines::Weight;
    let mut d = Drawing::new(view);
    d.weights = m.line_weights().at(DENSITY / view.scale);
    let (edges, rest): (Vec<_>, Vec<_>) = lines.into_iter().partition(|l| l.weight == Weight::Pen);
    let pts = |points: &[P2]| points.iter().map(|p| (p.0 as f32, p.1 as f32)).collect();
    for l in &edges {
        d.own(Some(l.owner));
        d.sub(l.sub);
        d.stroke(pts(&l.points), render::projection_pen(m, l.owner, l.sub), l.color, None, l.closed);
    }
    look.dress(&mut d);
    // Their colours have the view's say in them already, a halftone's too.
    if d.prims.len() == edges.len() {
        for (prim, l) in d.prims.iter_mut().zip(&edges) {
            if let Prim::Line { color, .. } = prim {
                *color = l.color;
            }
        }
    }
    d.weigh(|_| false);
    d.sub(None);
    for l in rest {
        let Weight::Pixels(width) = l.weight else { continue };
        d.own(Some(l.owner));
        d.push(Prim::Line { pts: pts(&l.points), width, color: l.color, dash: None, closed: l.closed });
    }
    d.own(None);
    d
}

/// Whether view `id` shows a picture of what lies past a line, whose edges a sheet may trace: a section, an elevation or a
/// detail of one.
fn traces(m: &Model, id: crate::ids::Guid) -> bool {
    match m.elements.get(id) {
        Some(Element::Section(_) | Element::Elevation(_)) => true,
        Some(Element::DetailView(v)) => v.target.is_none() && m.plan_level(id).is_none(),
        _ => false,
    }
}

/// Whether picture `p` is paper and nothing else.
fn blank(p: &view3d::Image) -> bool {
    p.rgba.as_chunks::<4>().0.iter().all(|p| *p == [PAPER.0, PAPER.1, PAPER.2, 255])
}

type SheetDrawing = (Drawing, Vec<(usize, Id)>);

/// Draw the sheet and track its primitive owners, optionally tracing vector projection in placed sections and elevations.
/// A trace that exceeds its budget fails the sheet with the viewport's id instead of returning a partial drawing.
pub(crate) fn draw_with_projection(m: &Model, id: impl Key, mut edges: Edges<'_>) -> Result<Option<SheetDrawing>, Id> {
    let Some(paper) = m.sheet(id).and_then(|_| m.sheet_paper(id)) else { return Ok(None) };
    let guid = m.guid(id);
    // What is on it, in the order of its ids: its viewports, and the 2D drawn on it.
    let on: Vec<(Id, &Element)> = m.on_sheet(id).into_iter().filter_map(|id| Some((id, m.elements.get(id)?))).collect();
    let views: Vec<(Id, &Viewport)> = on
        .iter()
        .filter_map(|&(vid, e)| match e {
            Element::Viewport(v) if v.sheet == guid => Some((vid, v)),
            _ => None,
        })
        .collect();
    let mut d = Drawing::new(page(paper));
    // The paper's own lines (the title block, the views' titles, schedules' rules) are annotation; its views come sized.
    d.weights = m.line_weights().at(m.units.default_scale());
    d.own(m.elements.id(id));
    folding_marks(&mut d, m, id, paper);
    d.notes.extend(crate::family::revision_table::left_out(m, guid));
    let mut scene = None;
    let mut drawn = Vec::new();
    let work = Work::new();
    split::note_lost(&mut d, m, guid);
    let views: Vec<_> = views
        .into_iter()
        .filter_map(|(vid, vp)| {
            let (view, (ox, oy)) = frame_in(m, &work, vid)?;
            Some((vid, vp, view, (ox, oy), (ox + view.width as f32 / 2.0, oy + view.height as f32 / 2.0)))
        })
        .collect();
    // Paper under a view, its own: a click anywhere over it (a cropped one, over its crop) picks it.
    let paper_under = |d: &mut Drawing, vp: &Viewport, view: &View, (ox, oy): (f32, f32)| {
        let [(x0, y0), (x1, y1)] = crop_box(m, vp.view, view).unwrap_or([(0.0, 0.0), (view.width as f32, view.height as f32)]);
        let ring = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)].map(|(x, y)| (ox + x, oy + y)).to_vec();
        d.push(Prim::Fill { rings: vec![ring], color: PAPER });
    };
    // The views' papers go down before any of them is drawn: the room round what a view shows, and all it leaves blank, hides
    // nothing of the view beside it. A table has no such room, and is read over its paper.
    let tabled = |vp: &Viewport| !has_view_title(m, vp.view);
    for (vid, vp, view, at, middle) in views.iter().filter(|(_, vp, ..)| !tabled(vp)) {
        d.own(Some(*vid));
        let start = d.prims.len();
        paper_under(&mut d, vp, view, *at);
        d.rotate_from(start, *middle, vp.angle);
    }
    for (vid, vp, view, (ox, oy), middle) in views {
        d.own(Some(vid));
        // Its frame, from the framing just made: a front end's border asks for no other.
        let size = P2(f64::from(view.width) / DENSITY, f64::from(view.height) / DENSITY);
        d.frames.push(Frame { id: vid, corners: corners_of(m, vp, size), title: None });
        let start = d.prims.len();
        if tabled(vp) {
            paper_under(&mut d, vp, &view, (ox, oy));
        }
        // A schedule's title is its first row; it has no view title under it.
        let titled = if split::draw(&mut d, m, vp, (ox, oy)) {
            Some(false)
        } else {
            let known = matches!(&edges, Edges::WhereTheyCan(busy) if busy.holds(vp.view, view));
            let traced = !known && !matches!(edges, Edges::Pictured) && traces(m, vp.view);
            let projection = match traced.then(|| render::section_trace(m, &work.of(m, vp.view), vp, view)) {
                None => None,
                // On screen a background of nothing but paper is not worth a texture, as the paper is under it: all but a scan's, and
                // one whose faces hide a picture placed at the view's back.
                Some(Ok(p)) => p.map(|(b, lines)| {
                    let kept = matches!(edges, Edges::Traced) || !blank(&b) || render::section_has_behind(m, vp.view);
                    (kept.then_some(b), lines)
                }),
                Some(Err(_)) => match &mut edges {
                    Edges::WhereTheyCan(busy) => {
                        busy.add(vp.view, view);
                        None
                    }
                    _ => return Err(vid),
                },
            };
            let busy = if let Edges::WhereTheyCan(busy) = &mut edges { Some(&mut **busy) } else { None };
            let titled =
                view_into(&mut d, m, &work, &mut scene, vp.view, m.elements.id(guid), view, (ox, oy), &mut drawn, projection, busy);
            if matches!(&edges, Edges::WhereTheyCan(busy) if busy.holds(vp.view, view)) {
                let name = m.view_name(vp.view).unwrap_or_default();
                d.notes.push(format!("\"{name}\" has too many edges to show as lines here: it is shown as a picture"));
            }
            titled
        };
        // The view and its paper turn about its middle; its title, drawn after, stays horizontal.
        d.rotate_from(start, middle, vp.angle);
        if titled != Some(true) {
            continue;
        }
        let Some(plan) = title_plan(m, vp.view, vp.scale, vp.angle, vp.at, vp.detail_number, &TitleStyle::of(m, vp)) else {
            continue;
        };
        if let Some(f) = d.frames.last_mut() {
            f.title = Some(plan.bounds);
        }
        d.part(Part::Projection);
        // The title: an annotation family's marks, or the name over a line and its scale under that when shown.
        if let Some(ft) = &plan.family {
            if let Some(family) = m.families.get(&ft.name) {
                render::annotation_marks(&mut d, m, &ft.name, family, &ft.values, ft.at, 0.0, false, 1.0);
            }
        } else {
            match (&plan.tt, &plan.name_layout) {
                (Some(tt), Some(name_layout)) => {
                    render::formatted_text(&mut d, tt, name_layout, plan.name_at);
                    let color = plan.color();
                    if plan.rule_visible {
                        d.line(&[P2(plan.x, plan.rule_y), P2(plan.x + plan.rule_len, plan.rule_y)], Pen::MEDIUM, color, false);
                    }
                    if let (Some(scale_tt), Some(scale_layout), Some(scale_at)) = (&plan.scale_tt, &plan.scale_layout, plan.scale_at) {
                        render::formatted_text(&mut d, scale_tt, scale_layout, scale_at);
                    }
                }
                _ => {
                    left(&mut d, &plan.name, plan.name_at, 3.0);
                    if plan.rule_visible {
                        d.line(&[P2(plan.x, plan.rule_y), P2(plan.x + plan.rule_len, plan.rule_y)], Pen::MEDIUM, INK, false);
                    }
                    if let (Some(scale), Some(scale_at)) = (&plan.scale, plan.scale_at) {
                        left(&mut d, scale, scale_at, 2.0);
                    }
                }
            }
        }
    }
    // Pictures lie over the views and under what is drawn and written on the sheet, or over that too.
    let images = |d: &mut Drawing, front: bool| {
        for &(nid, e) in &on {
            if let Element::Image(im) = e
                && im.front == front
            {
                d.own(Some(nid));
                render::image(d, m, im);
            }
        }
    };
    images(&mut d, false);
    for &(nid, e) in &on {
        if let Element::FilledRegion(r) = e
            && r.view == guid
        {
            d.own(Some(nid));
            render::filled_region(&mut d, m, r);
        }
    }
    for &(nid, e) in &on {
        if let Element::RepeatingDetail(r) = e
            && r.view == guid
        {
            d.own(Some(nid));
            render::detail_members(&mut d, m, &r.members(m), true);
        }
        if let Element::Text(n) = e
            && n.view == guid
            && render::opaque_note(m, e).is_none()
        {
            d.own(Some(nid));
            render::note(&mut d, m, n);
        }
        if let Element::Annotation(a) = e
            && a.view == guid
        {
            d.own(Some(nid));
            render::annotation_symbol(&mut d, m, a, true);
        }
        if let Element::Table(t) = e
            && t.view == guid
        {
            d.own(Some(nid));
            let (w, h) = table::size(m, t);
            let corners = [P2(t.at.0, t.at.1), P2(t.at.0 + w, t.at.1), P2(t.at.0 + w, t.at.1 - h), P2(t.at.0, t.at.1 - h)];
            d.frames.push(Frame { id: nid, corners, title: None });
            table::draw(&mut d, m, t);
        }
        if let Element::DetailLine(l) = e
            && l.view == guid
        {
            d.own(Some(nid));
            render::detail_line(&mut d, m, l);
            render::cloud_tags(&mut d, m, nid, |_| true);
        }
    }
    for &(nid, e) in &on {
        if let Some(n) = render::opaque_note(m, e)
            && n.view == guid
        {
            d.own(Some(nid));
            render::note(&mut d, m, n);
        }
    }
    images(&mut d, true);
    d.own(None);
    d.weigh(|_| true);
    Ok(Some((d, drawn)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Session;
    use crate::geom::P2;
    use crate::graphics::testing::run;
    use crate::render::{POCHE, png};
    use serde_json::json;

    fn pixel(png: &[u8], (x, y): (f32, f32)) -> (u8, u8, u8) {
        let pm = tiny_skia::Pixmap::decode_png(png).unwrap();
        let c = pm.pixel(x as u32, y as u32).unwrap();
        (c.red(), c.green(), c.blue())
    }

    fn traced_fixture_sheet(s: &mut Session, view: Id) -> (Id, Id) {
        let id = run(s, "sheet", json!({"name": "Views", "title_block": "none"}))["id"].as_u64().unwrap();
        let vp = run(s, "place", json!({"sheet": "A101", "view": view, "at": [210, 145], "scale": 50}))["id"].as_u64().unwrap();
        (id, vp)
    }

    #[test]
    fn a_placed_views_lines_keep_the_end_caps_of_their_styles() {
        use crate::lines::LineCap;
        let mut s = Session::new();
        run(&mut s, "wall", json!({"points": [[0, 2000], [6000, 2000]], "height": 3000}));
        let section = run(&mut s, "section", json!({"start": [0, 0], "end": [6000, 0], "depth": 4000}))["id"].as_u64().unwrap();
        let drafting = run(&mut s, "drafting_view", json!({"name": "Notes", "scale": 50}))["id"].as_u64().unwrap();
        let styles = [
            ("Round", "round", [200, 10, 10], LineCap::Round),
            ("Square", "square", [10, 200, 10], LineCap::Square),
            ("Butt", "butt", [10, 10, 200], LineCap::Butt),
            ("Diamond", "diamond", [200, 10, 200], LineCap::Diamond),
        ];
        for (name, cap, color, _) in styles {
            run(&mut s, "line_style", json!({"name": name, "pen": 6, "color": color, "cap": cap}));
        }
        for view in [100000, section, drafting] {
            for (i, (name, ..)) in styles.iter().enumerate() {
                let y = 500 + 400 * i;
                run(&mut s, "detail_line", json!({"view": view, "start": [1000, y], "end": [4000, y], "style": name}));
            }
            let sheet = run(&mut s, "sheet", json!({"name": "Caps", "title_block": "none"}))["id"].as_u64().unwrap();
            run(&mut s, "place", json!({"sheet": sheet, "view": view, "at": [210, 145], "scale": 50}));
            let d = draw(&s.model, sheet).unwrap();
            for (name, _, [r, g, b], cap) in styles {
                let of = |p: &Prim| matches!(p, Prim::Line { color, .. } if *color == Rgb(r, g, b));
                let caps: Vec<LineCap> = (0..d.prims.len()).filter(|&i| of(&d.prims[i])).map(|i| d.cap(i)).collect();
                assert_eq!(caps, [cap], "{name} in view {view}");
            }
        }
    }

    #[test]
    fn a_sheet_shows_a_hidden_doors_opening_and_a_demolished_ones_infill_as_its_plan_does() {
        let mut s = Session::new();
        run(&mut s, "wall", json!({"points": [[0, 0], [10000, 0], [10000, 5000], [0, 5000]], "closed": true}));
        let gone = run(&mut s, "door", json!({"at": [2600, 0]}))["id"].as_u64().unwrap();
        run(&mut s, "door", json!({"at": [7400, 0]}));
        run(&mut s, "modify", json!({"id": gone, "params": {"Phase Demolished": "New Construction"}}));
        let shown = json!({"view": "Level 1", "phase": "New Construction", "phase_filter": "Show Previous + New", "hide": ["door"]});
        run(&mut s, "graphics", shown);
        let plan = s.model.levels()[0].0;
        let view = framing_alone(&s.model, plan, 50.0).unwrap();
        let own = png(&render::draw_at(&s.model, plan, view, 1.0)).unwrap();
        let sheeted = png(&draw_view(&s.model, plan, 50.0).unwrap()).unwrap();
        let at = |png: &[u8], x: f64| pixel(png, view.px(P2(x, 0.0)));
        let paper = pixel(&own, view.px(P2(5000.0, 2500.0)));
        assert_eq!(at(&own, 7400.0), paper, "the plan leaves the hidden door's opening");
        for x in [2600.0, 5000.0, 7400.0] {
            assert_eq!(at(&sheeted, x), at(&own, x), "{x}");
        }
        // The jambs of the infill and of the opening too: the wall's whole length, a hair inside its face.
        let row = |png: &[u8]| {
            let (a, b) = (view.px(P2(-200.0, 40.0)), view.px(P2(10200.0, 40.0)));
            (a.0 as u32..b.0 as u32).map(|x| pixel(png, (x as f32, a.1))).collect::<Vec<_>>()
        };
        assert_eq!(row(&sheeted), row(&own));
    }

    #[test]
    fn a_section_on_a_sheet_has_the_viewports_title_and_not_its_own_too() {
        let mut s = Session::new();
        run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0]]}));
        let id = run(&mut s, "section", json!({"start": [-500, -1000], "end": [4500, -1000], "name": "Long One"}))["id"].as_u64().unwrap();
        let view = framing_alone(&s.model, id, 50.0).unwrap();
        let own = render::section(&s.model, id, view);
        let sheeted = render::section_at(&s.model, id, view, 1.0);
        let named = |d: &Drawing| d.owners.iter().zip(&d.parts).any(|(o, part)| o.is_none() && *part == Part::Text);
        assert_eq!((named(&own), named(&sheeted)), (true, false));
    }

    #[test]
    fn traced_sheet_styles_clips_and_turns_the_projection() {
        let mut s = Session::new();
        let mut wall = |x, y| run(&mut s, "wall", json!({"points": [[x, y], [x + 1200, y]], "height": 3000}))["ids"][0].as_u64().unwrap();
        let (near, seen, far) = (wall(0, -750), wall(1500, 0), wall(5200, 3000));
        let cabinet = run(&mut s, "component", json!({"family": "Base Cabinet", "at": [3900, 1700]}))["id"].as_u64().unwrap();
        let round = run(&mut s, "column", json!({"at": [5100, 900], "type": "Round 300"}))["id"].as_u64().unwrap();
        let floor =
            run(&mut s, "floor", json!({"level": "Level 2", "boundary": [[5500, 500], [7900, 500], [7900, 1400], [5500, 1400]]}))["id"]
                .as_u64()
                .unwrap();
        let attached = run(&mut s, "column", json!({"at": [5950, 900], "type": "Round 300", "attach_top": floor}))["id"].as_u64().unwrap();
        let structural =
            run(&mut s, "structural_column", json!({"at": [7500, 900], "type": "Concrete Round 400", "attach_top": floor}))["id"]
                .as_u64()
                .unwrap();
        let scan = tempfile::Builder::new().suffix(".xyz").tempfile().unwrap();
        std::fs::write(scan.path(), "6800 1000 1800 12 123 234\n").unwrap();
        run(&mut s, "point_cloud", json!({"path": scan.path(), "units": "mm", "origin": "file"}));
        let elevation =
            run(&mut s, "elevation", json!({"reference": [[-1000, 0], [8000, 0]], "at": [3500, -1000]}))["id"].as_u64().unwrap();
        run(&mut s, "modify", json!({"id": elevation, "near": 500, "depth": 3000}));
        run(&mut s, "object_styles", json!({"categories": {"casework": {"projection": 8}}}));
        run(
            &mut s,
            "graphics",
            json!({"view": elevation, "hide": ["floor"], "categories": {"wall": {"projection": {"weight": 12, "color": "#ac0020"}}}}),
        );
        let (sheet, vp) = traced_fixture_sheet(&mut s, elevation);
        for n in [50.0, 100.0] {
            run(&mut s, "modify", json!({"id": vp, "scale": n, "angle": 90}));
            let (d, drawn) = draw_with_projection(&s.model, sheet, Edges::Traced).unwrap().unwrap();
            let image = |d: &Drawing| d.prims.iter().find(|p| matches!(p, Prim::Image { .. })).unwrap().clone();
            let Prim::Image { rgba, angle, .. } = image(&d) else { panic!("missing picture") };
            let Prim::Image { rgba: legacy, .. } = image(&draw(&s.model, sheet).unwrap()) else { panic!("missing legacy picture") };
            assert_ne!(angle, 0.0);
            let dots = |bytes: &[u8]| bytes.as_chunks::<4>().0.iter().filter(|p| **p == [12, 123, 234, 255]).count();
            assert!(dots(&rgba) > 0 && dots(&rgba) == dots(&legacy));
            assert!(rgba.as_chunks::<4>().0.iter().all(|p| *p == [255; 4] || *p == [12, 123, 234, 255]));
            assert!(!drawn.iter().any(|&(_, id)| id == near || id == far));
            for owner in [round, attached, structural] {
                let column: Vec<_> = drawn.iter().filter_map(|&(i, id)| (id == owner).then_some(&d.prims[i])).collect();
                assert!(
                    matches!(column.as_slice(), [Prim::Line { pts, closed: true, .. }] if pts.len() == 5),
                    "column {owner} at 1:{n} should have one rectangular silhouette, got {} paths",
                    column.len()
                );
            }
            for (owner, pen, expected) in [(seen, 12, Rgb(172, 0, 32)), (cabinet, 8, view3d::EDGE)] {
                let lines: Vec<_> = drawn.iter().filter_map(|&(i, id)| (id == owner).then_some(&d.prims[i])).collect();
                let w = (s.model.line_weights().at(n).mm(Pen(pen), false) * DENSITY) as f32;
                assert!(!lines.is_empty());
                assert!(lines.iter().all(|p| matches!(p, Prim::Line { width, color, .. } if (*width, *color) == (w, expected))));
                // The wall's long, vertical silhouette turns into a horizontal stroke on the paper.
                assert!(owner != seen || lines.iter().any(|p| matches!(p, Prim::Line { pts, .. } if pts.windows(2).any(|p| (p[0].0 - p[1].0).abs() > 140.0 && (p[0].1 - p[1].1).abs() < 0.01))));
            }
        }
    }

    #[test]
    fn traced_sheet_draws_a_long_elevation_in_parts_with_its_details_and_family_lines() {
        let mut s = Session::new();
        // 40 m at 1:50 is wider than the largest picture.
        let wall = run(&mut s, "wall", json!({"points": [[0, 0], [40000, 0]], "height": 3000}))["ids"][0].as_u64().unwrap();
        // Drawn on the family's Center (Front/Back) plane, which the elevation looks at.
        let plane = crate::family::CENTER_FRONT_BACK.to_string();
        let line = json!({"start": [-400, 0, 500], "end": [400, 0, 500], "host": {"plane": plane}});
        run(&mut s, "family", json!({"name": "Mark", "category": "generic", "types": {"A": {}}, "model_lines": [line]}));
        let marks = [2000, 38000]
            .map(|x| run(&mut s, "component", json!({"family": "Mark", "type": "A", "at": [x, -300]}))["id"].as_u64().unwrap());
        let hidden = run(&mut s, "component", json!({"family": "Mark", "type": "A", "at": [20000, 900]}))["id"].as_u64().unwrap();
        let elevation =
            run(&mut s, "elevation", json!({"reference": [[-1000, 0], [41000, 0]], "at": [20000, -1000]}))["id"].as_u64().unwrap();
        run(&mut s, "modify", json!({"id": elevation, "depth": 3000}));
        let detail = run(&mut s, "detail_view", json!({"parent": elevation, "name": "Mark", "region": [[1000, 0], [4000, 2000]]}))["id"]
            .as_u64()
            .unwrap();
        let (sheet, vp) = traced_fixture_sheet(&mut s, elevation);
        let (view, _) = frame(&s.model, vp).unwrap();
        assert!(view.width > view3d::MAX_SIDE, "{}", view.width);
        let lines = |s: &Session| {
            let (d, drawn) = draw_with_projection(&s.model, sheet, Edges::Traced).unwrap().unwrap();
            drawn
                .iter()
                .filter_map(|&(i, id)| match &d.prims[i] {
                    Prim::Line { pts, .. } => Some((id, pts.clone())),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let seen = lines(&s);
        // The wall is outlined from end to end, 800 mm of paper, whatever the parts.
        let ends = seen.iter().filter(|(id, _)| *id == wall).flat_map(|(_, pts)| pts.iter().map(|p| p.0));
        let (lo, hi) = ends.fold((f32::MAX, f32::MIN), |(lo, hi), x| (lo.min(x), hi.max(x)));
        assert!((f64::from(hi - lo) - 800.0 * DENSITY).abs() < 4.0, "{lo} {hi}");
        for mark in marks {
            // One line, or two that lap over each other where the elevation's parts meet: 800 mm at 1:50, with no gap.
            let mut own: Vec<(f32, f32)> = seen
                .iter()
                .filter(|(id, _)| *id == mark)
                .map(|(_, pts)| pts.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p.0), hi.max(p.0))))
                .collect();
            own.sort_by(|a, b| a.0.total_cmp(&b.0));
            assert!(own.windows(2).all(|w| w[1].0 <= w[0].1), "a gap in it: {own:?}");
            let (lo, hi) = own.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p.0), hi.max(p.1)));
            assert!((f64::from(hi - lo) - 16.0 * DENSITY).abs() < 4.0, "a family's line is a line: {own:?}");
        }
        assert!(!seen.iter().any(|(id, _)| *id == hidden), "behind the wall it isn't drawn");
        // The detail of it is traced too, and holds the one mark in its region.
        run(&mut s, "delete", json!({"ids": [vp]}));
        run(&mut s, "place", json!({"sheet": "A101", "view": detail, "at": [210, 145], "scale": 20}));
        let seen = lines(&s);
        assert!(seen.iter().any(|(id, _)| *id == marks[0]) && !seen.iter().any(|(id, _)| *id == marks[1]));
    }

    #[test]
    fn traced_sheet_returns_the_edge_cap_error() {
        let mut s = Session::new();
        run(&mut s, "type", json!({"category": "column", "name": "Strip", "width": 20, "depth": 100}));
        // At 1:50, each of the 140 isolated strips contributes two 3700-pixel sides, exceeding the million-edge cap.
        for i in 0..140 {
            run(&mut s, "column", json!({"at": [40 * i, 500], "type": "Strip", "height": 37000}));
        }
        let sec = run(&mut s, "section", json!({"start": [-500, 0], "end": [6100, 0]}))["id"].as_u64().unwrap();
        let (sheet, vp) = traced_fixture_sheet(&mut s, sec);
        assert!(draw_with_projection(&s.model, sheet, Edges::Pictured).unwrap().is_some());
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("over-budget.pdf");
        let p = json!({"format": "pdf", "view": sheet, "path": path, "pdf": {"vector_projected_edges": true}});
        let error = s.execute("export", &p).unwrap_err();
        assert!(error.contains(&format!("viewport {vp} exceeded the projected edge trace budget")), "{error}");
        assert!(!path.exists());
        // On screen it keeps its picture, and says so.
        let mut busy = Busy::default();
        let shown = draw_on_screen(&s.model, sheet, &mut busy).unwrap();
        assert_eq!(busy.views.len(), 1, "remembered");
        assert_eq!((busy.untold(&s.model), busy.untold(&s.model)), (vec!["Section 1".to_string()], vec![]), "told once");
        assert!(shown.prims.iter().any(|p| matches!(p, Prim::Image { .. })));
        assert!(shown.notes.iter().any(|n| n.contains("too many edges")), "{:?}", shown.notes);
    }

    #[test]
    fn on_screen_a_sheet_shows_the_lines_a_vector_pdf_may_and_only_they_differ_from_its_drawing() {
        let mut s = Session::new();
        s.script(crate::sample::SAMPLE).unwrap();
        let sheet =
            s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Sheet(sh) if sh.number == "A102").then_some(*id)).unwrap();
        let of = |d: &Drawing| {
            let lines = d.prims.iter().zip(&d.owners).filter_map(|(p, o)| match p {
                Prim::Line { pts, width, color, closed, .. } => Some((*o, pts.clone(), *width, *color, *closed)),
                _ => None,
            });
            lines.collect::<Vec<_>>()
        };
        let (traced, _) = draw_with_projection(&s.model, sheet, Edges::Traced).unwrap().unwrap();
        let (screen, drawn) = draw_with_projection(&s.model, sheet, Edges::WhereTheyCan(&mut Busy::default())).unwrap().unwrap();
        assert!(of(&screen) == of(&traced), "the screen's lines are the PDF's");
        let pictures = |d: &Drawing| d.prims.iter().filter(|p| matches!(p, Prim::Image { .. })).count();
        assert_eq!((pictures(&draw(&s.model, sheet).unwrap()), pictures(&screen)), (3, 0), "nothing left to show in a picture");
        // Every line of a view is its viewport's on the paper.
        for (i, _) in drawn {
            assert!(matches!(s.model.elements.get(screen.owners[i].unwrap()), Some(Element::Viewport(_))));
        }
    }

    #[test]
    fn traced_sheet_regions_keep_only_uncovered_projection() {
        let mut s = Session::new();
        run(
            &mut s,
            "family",
            json!({"name": "Two forms", "options": {"cut_in_views": true}, "types": {"A": {}}, "forms": [
            {"profile": [[0, -300], [1800, -300], [1800, 1800], [0, 1800]], "to": 2000},
            {"profile": [[700, 600], [2400, 600], [2400, 900], [700, 900]], "to": 1300}]}),
        );
        let owner = run(&mut s, "component", json!({"family": "Two forms", "at": [0, 0]}))["id"].as_u64().unwrap();
        let sec = run(&mut s, "section", json!({"start": [-500, 0], "end": [4000, 0]}))["id"].as_u64().unwrap();
        run(&mut s, "graphics", json!({"view": sec, "elements": {owner.to_string(): {"projection": {"weight": 12, "color": "#ff0000"}}}}));
        let (sheet, vp) = traced_fixture_sheet(&mut s, sec);
        run(&mut s, "filled_region_type", json!({"name": "Blue", "foreground": "Solid fill", "foreground_color": [0, 0, 255]}));
        let corners = [[800, 800], [3200, 800], [3200, 1600], [800, 1600]];
        run(
            &mut s,
            "filled_region",
            json!({"view": sec, "type": "Blue", "line_style": null,
            "sketch": (0..4).map(|i| [corners[i], corners[(i + 1) % 4]]).collect::<Vec<_>>()}),
        );
        for masking in [false, true] {
            run(&mut s, "filled_region_type", json!({"name": "Blue", "masking": masking}));
            let (d, drawn) = draw_with_projection(&s.model, sheet, Edges::Traced).unwrap().unwrap();
            let (v, (ox, oy)) = frame(&s.model, vp).unwrap();
            let [inside, outside] = [1500.0, 2700.0].map(|x| P2(x, 1300.0)).map(|p| v.px(p)).map(|(x, y)| (x + ox, y + oy));
            assert!(drawn.iter().any(|&(i, id)| id == owner && matches!(&d.prims[i], Prim::Line { pts, color: Rgb(255, 0, 0), .. }
                if pts.windows(2).any(|p| p[0].0.min(p[1].0) < inside.0 && p[0].0.max(p[1].0) > inside.0 && (p[0].1 - inside.1).abs() < 2.0))));
            let png = png(&d).unwrap();
            assert_eq!(pixel(&png, inside), (0, 0, 255));
            assert_eq!(pixel(&png, outside), if masking { (0, 0, 255) } else { (255, 0, 0) });
        }
    }

    /// Groups' headings and footers are rows of the table between the elements', and a heading over two columns is over them
    /// alone.
    #[test]
    fn a_grouped_schedule_is_laid_out_with_its_headings_its_footers_and_its_shared_headings() {
        let mut s = Session::new();
        s.script(
            r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
               wall {"points": [[4000,0],[4000,6000]]}
               room {"point": [2000, 3000], "name": "Living"}
               room {"point": [6000, 3000], "name": "Kitchen"}
               sheet {"name": "Areas"}
               schedule {"name": "Rooms", "category": "rooms", "fields": ["Name", {"name": "Area", "total": true, "over": "Size"}, {"name": "Perimeter", "over": "Size"}], "sort": [{"field": "Name", "header": true, "footer": true}]}
               place {"sheet": "A101", "view": "Rooms", "at": [100, 220]}"#,
        )
        .unwrap();
        let (id, sc) =
            s.model.elements.iter().find_map(|(id, e)| if let Element::Schedule(sc) = e { Some((*id, sc.clone())) } else { None }).unwrap();
        let t = table_of(&s.model, Some(id), &sc, None);
        let group = |r: usize| [Reading::Opens { level: 0 }, Reading::Cells(r), Reading::Closes { from: 0, to: 1 }];
        assert_eq!(t.kinds, [group(0).as_slice(), &group(1), &[Reading::Totals]].concat());
        let first: Vec<&str> = t.rows.iter().map(|r| r[0].as_str()).collect();
        assert_eq!(first, ["Kitchen", "Kitchen", "Total Kitchen", "Living", "Living", "Total Living", "Total"]);
        assert_eq!(t.rows[1][1], t.rows[2][1], "one room, its own total");
        assert_eq!(t.over, [(1, 3, "Size".to_string())]);
        assert!(t.over_h > 0.0 && t.head > t.over_h);
        assert_eq!((t.looks.len(), t.row_heights.len()), (7, 7));
        // Without them it is as it always was.
        s.execute("schedule", &serde_json::json!({"name": "Rooms", "sort": ["Name"], "fields": ["Name", {"name": "Area", "total": true}]}))
            .unwrap();
        let Some(Element::Schedule(sc)) = s.model.elements.get(id) else { panic!("the schedule") };
        let t = table_of(&s.model, Some(id), sc, None);
        assert_eq!((t.rows.len(), t.over_h, t.head), (3, 0.0, ROW));
    }

    #[test]
    fn sheets_draw_a_title_block_and_their_views_at_scale() {
        let mut s = Session::new();
        crate::title_block_sheet_tests::load_title_block(&mut s);
        s.script(
            r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
               sheet {"name": "Plans", "title_block": "Test Title Block: A3"}
               place {"sheet": "A101", "view": 100000}"#,
        )
        .unwrap();
        // Walls 3 to 6, the sheet 7, its title block 8, its viewport 9.
        let d = draw(&s.model, 100006).unwrap();
        let png = png(&d).unwrap();
        let dark = |at: (f32, f32)| {
            let (r, g, b) = pixel(&png, at);
            r < 120 && g < 120 && b < 120
        };
        assert!(dark(d.view.px(P2(10.0, 150.0))), "the title block's border, 10 mm in from the left");
        assert!(dark(d.view.px(P2(410.0, 10.0))), "the border's bottom right");
        // The plan at 1 : 100, where the viewport puts it: a wall in poché.
        let (v, (ox, oy)) = frame(&s.model, 100008).unwrap();
        let at = |p: P2| {
            let (x, y) = v.px(p);
            (x + ox, y + oy)
        };
        assert_eq!(pixel(&png, at(P2(4000.0, 0.0))), (POCHE.0, POCHE.1, POCHE.2));
        assert!((v.scale - DENSITY / 100.0).abs() < 1e-12, "1 : 100");
        // What a viewport draws is the viewport's to pick; the title block's lines are the title block's, as Revit's.
        assert_eq!(d.pick(at(P2(4000.0, 0.0)), 2.0), Some(100008));
        assert_eq!(d.pick(d.view.px(P2(10.0, 150.0)), 2.0), Some(100007));
    }

    #[test]
    fn a_viewport_turns_about_its_middle() {
        let mut s = Session::new();
        s.script(
            r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
               sheet {"name": "Plans"}
               place {"sheet": "A101", "view": 100000}"#,
        )
        .unwrap();
        let viewport = s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Viewport(_)).then_some(*id)).expect("a viewport");
        let (view, (ox, oy)) = frame(&s.model, viewport).unwrap();
        let (x, y) = view.px(P2(4000.0, 0.0));
        let d = draw(&s.model, 100006).unwrap();
        let paper = d.view.mm((x + ox, y + oy));
        let centre = s.model.elements.get(viewport).and_then(|e| match e {
            Element::Viewport(v) => Some(v.at),
            _ => None,
        });
        let centre = centre.unwrap();
        // A quarter turn counter-clockwise on the paper: (dx, dy) -> (-dy, dx).
        let (dx, dy) = (paper.0 - centre.0, paper.1 - centre.1);
        let turned = P2(centre.0 - dy, centre.1 + dx);
        s.execute("rotate", &serde_json::json!({"ids": [viewport], "angle": 90})).unwrap();
        let (_, angle) = s
            .model
            .elements
            .get(viewport)
            .and_then(|e| match e {
                Element::Viewport(v) => Some((v.at, v.angle)),
                _ => None,
            })
            .unwrap();
        assert!((angle - 90.0).abs() < 1e-3, "{angle}");
        let d = draw(&s.model, 100006).unwrap();
        let png = png(&d).unwrap();
        assert_eq!(pixel(&png, d.view.px(turned)), (POCHE.0, POCHE.1, POCHE.2), "the turned wall is there");
        assert_ne!(pixel(&png, d.view.px(paper)), (POCHE.0, POCHE.1, POCHE.2), "and no longer where it was");
    }

    #[test]
    fn a_viewport_angle_is_normalized() {
        let mut s = Session::new();
        s.script(
            r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
               sheet {"name": "Plans"}
               place {"sheet": "A101", "view": 100000}"#,
        )
        .unwrap();
        let viewport = s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Viewport(_)).then_some(*id)).expect("a viewport");
        s.execute("modify", &serde_json::json!({"ids": [viewport], "angle": -90})).unwrap();
        let angle = |s: &Session| match s.model.elements.get(viewport) {
            Some(Element::Viewport(v)) => v.angle,
            _ => f64::NAN,
        };
        assert_eq!(angle(&s), 270.0);
        s.execute("modify", &serde_json::json!({"ids": [viewport], "angle": 450})).unwrap();
        assert_eq!(angle(&s), 90.0);
        s.execute("rotate", &serde_json::json!({"ids": [viewport], "angle": 45})).unwrap();
        assert!((angle(&s) - 135.0).abs() < 1e-3, "{}", angle(&s));
    }

    #[test]
    fn a_viewport_follows_its_views_scale_unless_it_was_given_one() {
        let mut s = Session::new();
        s.script(
            r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
               section {"start": [-1000, 3000], "end": [9000, 3000]}
               sheet {"name": "Plans"}
               sheet {"name": "Sections"}
               place {"sheet": "A101", "view": "Level 1"}
               place {"sheet": "A102", "view": "Section 1", "scale": 50}"#,
        )
        .unwrap();
        let vp = |s: &Session, name: &str| -> (Id, Viewport) {
            s.model
                .elements
                .iter()
                .find_map(|(id, e)| match e {
                    Element::Viewport(v) if s.model.view_name(v.view) == Some(name) => Some((*id, v.clone())),
                    _ => None,
                })
                .expect("a viewport of that view")
        };
        let paper = |s: &Session, id: Id| {
            let (v, _) = frame(&s.model, id).unwrap();
            P2(f64::from(v.width) / DENSITY, f64::from(v.height) / DENSITY)
        };
        let (plan, placed) = vp(&s, "Level 1");
        assert_eq!((placed.scale, placed.follow_scale), (100.0, true), "placed at the view's own scale");
        let before = paper(&s, plan);
        // The view's scale changes: its viewport takes it, and the sheet's title gives it.
        s.execute("scale", &serde_json::json!({"view": "Level 1", "scale": 50})).unwrap();
        let (plan, now) = vp(&s, "Level 1");
        assert_eq!(now.scale, 50.0, "the viewport takes the view's new scale");
        assert_eq!(paper(&s, plan), size(&s.model, s.model.elements.id(now.view).unwrap(), 50.0).unwrap(), "and is drawn at it");
        assert!(paper(&s, plan).0 > before.0 * 1.5, "{:?} against {before:?}", paper(&s, plan));
        let sheet = s.model.sheet_numbered("A101").unwrap();
        assert_eq!(scale_text(&s.model, sheet), "1 : 50");
        // One placed at a scale of its own keeps it: its view's scale no longer moves it.
        let (section, pinned) = vp(&s, "Section 1");
        assert_eq!((pinned.scale, pinned.follow_scale), (50.0, false), "told a scale of its own");
        s.execute("scale", &serde_json::json!({"view": "Section 1", "scale": 20})).unwrap();
        let (_, kept) = vp(&s, "Section 1");
        assert_eq!(kept.scale, 50.0, "it keeps the scale it was placed at");
        assert_eq!(paper(&s, section), size(&s.model, s.model.elements.id(kept.view).unwrap(), 50.0).unwrap());
        let sheet = s.model.sheet_numbered("A102").unwrap();
        assert_eq!(scale_text(&s.model, sheet), "1 : 50");
        // Given a scale and told to follow in the same step, it follows: it takes its view's scale, not the one given.
        s.execute("modify", &serde_json::json!({"id": section, "scale": 10, "follow_scale": true})).unwrap();
        let (_, now) = vp(&s, "Section 1");
        assert_eq!((now.scale, now.follow_scale), (20.0, true));
        s.execute("scale", &serde_json::json!({"view": "Section 1", "scale": 25})).unwrap();
        assert_eq!(vp(&s, "Section 1").1.scale, 25.0, "and follows it from then on");
        // Given a scale alone, it keeps it.
        s.execute("modify", &serde_json::json!({"id": section, "scale": 10})).unwrap();
        assert_eq!((vp(&s, "Section 1").1.scale, vp(&s, "Section 1").1.follow_scale), (10.0, false));
    }

    #[test]
    fn a_schedule_on_a_sheet_shows_its_own_fields_and_its_totals_in_the_projects_language() {
        let mut s = Session::new();
        s.script(
            r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
               room {"point": [4000, 3000], "name": "Living"}
               sheet {"name": "Areas"}
               schedule {"name": "Room Areas", "category": "rooms", "fields": ["Name", {"name": "Area", "total": true}, {"name": "Big", "formula": "Area > 40", "kind": "yesno"}]}
               place {"sheet": "A101", "view": "Room Areas", "at": [100, 220]}"#,
        )
        .unwrap();
        let (id, sc) =
            s.model.elements.iter().find_map(|(id, e)| if let Element::Schedule(sc) = e { Some((*id, sc.clone())) } else { None }).unwrap();
        let t = table_of(&s.model, Some(id), &sc, None);
        assert_eq!(t.headings, ["Name", "Area", "Big"]);
        assert_eq!(t.rows, [vec!["Living", "48.00 m²", "Yes"], vec!["Total", "48.00 m²", ""]]);
        assert_eq!(t.kinds, [Reading::Cells(0), Reading::Totals]);
        // A row more than its rows and headings: its totals.
        let vp = s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Viewport(_)).then_some(*id)).unwrap();
        let (frame, _) = frame(&s.model, vp).unwrap();
        assert_eq!(frame.height as f32, TITLE_ROW + 3.0 * ROW);
        s.execute("language", &serde_json::json!({"code": "pt"})).unwrap();
        let t = table_of(&s.model, Some(id), &sc, None);
        assert_eq!((t.headings[1].as_str(), t.rows[0][2].as_str(), t.rows[1][0].as_str()), ("Área", "Sim", "Total"));
    }

    #[test]
    fn schedules_3d_views_and_notes_go_on_sheets() {
        let mut s = Session::new();
        crate::title_block_sheet_tests::load_title_block(&mut s);
        s.script(
            r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
               room {"point": [4000, 3000], "name": "Living"}
               sheet {"name": "Schedules", "title_block": "Test Title Block: A3"}
               place {"sheet": "A101", "view": "Room Schedule", "at": [100, 220]}
               place {"sheet": "A101", "view": "{3D}", "at": [300, 150], "scale": 200}
               text {"view": "A101", "text": "Not for construction", "at": [30, 40]}"#,
        )
        .unwrap();
        // Walls 3 to 6, the room 7, the sheet 8 and its title block 9; the schedule 10 and its viewport 11; the 3D
        // view 12 and its viewport 13; the note 14.
        let d = draw(&s.model, 100007).unwrap();
        let png = png(&d).unwrap();
        let dark = |at: (f32, f32)| {
            let (r, g, b) = pixel(&png, at);
            r < 120 && g < 120 && b < 120
        };
        // The schedule's rules: its outline's top left corner, and the line under its headings.
        let (table, (ox, oy)) = frame(&s.model, 100010).unwrap();
        assert!(table.width > 200 && table.height > 100, "{table:?}");
        assert!(dark((ox + 0.5, oy + 0.5)), "its outline");
        assert_eq!(d.pick((ox + 4.0, oy + 4.0), 2.0), Some(100010));
        // The 3D view's picture: shaded faces, not paper, somewhere in its frame.
        let (picture, (x3, y3)) = frame(&s.model, 100012).unwrap();
        let pm = tiny_skia::Pixmap::decode_png(&png).unwrap();
        let shaded = (0..picture.width)
            .flat_map(|x| (0..picture.height).map(move |y| (x, y)))
            .filter_map(|(x, y)| pm.pixel(x3 as u32 + x, y3 as u32 + y))
            .filter(|c| (c.red(), c.green(), c.blue()) != (255, 255, 255))
            .count();
        assert!(shaded > 100, "{shaded}");
        // The note, on the paper.
        let at = d.view.px(P2(30.0, 40.0));
        assert_eq!(d.pick((at.0 + 1.0, at.1 + 6.0), 2.0), Some(100013));
    }

    #[test]
    fn a_3d_view_on_a_sheet_is_drawn_in_its_visual_style() {
        let mut s = Session::new();
        crate::title_block_sheet_tests::load_title_block(&mut s);
        s.script(
            r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
               sheet {"name": "Views", "title_block": "Test Title Block: A3"}
               place {"sheet": "A101", "view": "{3D}", "at": [300, 150], "scale": 200}"#,
        )
        .unwrap();
        // Walls 3 to 6, the sheet 7, its title block 8, the 3D view 9 and its viewport 10.
        let inked = |s: &Session| {
            let d = draw(&s.model, 100006).unwrap();
            let (picture, (x, y)) = frame(&s.model, 100009).unwrap();
            let pm = tiny_skia::Pixmap::decode_png(&png(&d).unwrap()).unwrap();
            (0..picture.width)
                .flat_map(|px| (0..picture.height).map(move |py| (px, py)))
                .filter_map(|(px, py)| pm.pixel(x as u32 + px, y as u32 + py))
                .filter(|c| (c.red(), c.green(), c.blue()) != (255, 255, 255))
                .count()
        };
        let shaded = inked(&s);
        s.execute("visual_style", &serde_json::json!({"view": 100008, "style": "wireframe"})).unwrap();
        let wire = inked(&s);
        assert!(wire > 50 && wire < shaded / 4, "{wire} of {shaded}");
    }

    #[test]
    fn a_schedules_formatting_letters_its_sheet_table_and_weighs_its_rules() {
        let mut s = Session::new();
        s.script(
            r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
               room {"point": [4000, 3000], "name": "Living"}
               text_type {"name": "Red Table", "size": 5.0, "color": [255, 0, 0]}
               sheet {"name": "Areas"}
               schedule {"name": "Room Areas", "category": "rooms", "fields": ["Name", "Area", {"name": "Zero", "formula": "0"}], "suppress_zero": true}
               place {"sheet": "A101", "view": "Room Areas", "at": [100, 220]}"#,
        )
        .unwrap();
        let id = s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Schedule(_)).then_some(*id)).unwrap();
        let sheet = s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Sheet(_)).then_some(*id)).unwrap();
        let guid = s.model.guid(id);
        let viewport =
            s.model.elements.iter().find_map(|(vid, e)| matches!(e, Element::Viewport(vp) if vp.view == guid).then_some(*vid)).unwrap();
        let sc = |s: &Session| match s.model.elements.get(id) {
            Some(Element::Schedule(sc)) => sc.clone(),
            other => panic!("expected a schedule, got {other:?}"),
        };
        let weights = s.model.line_weights().at(s.model.units.default_scale());
        let frame_line = |d: &Drawing| -> (f32, Option<Pen>) {
            // The frame contour below the title: its bottom line is the last horizontal line the table draws (the
            // title's bottom line is the body's top side, not a separate frame side).
            d.prims
                .iter()
                .zip(&d.pens)
                .zip(&d.owners)
                .rev()
                .find_map(|((p, pen), owner)| match p {
                    Prim::Line { pts, width, closed: false, .. }
                        if *owner == Some(viewport)
                            && pts.len() == 2
                            && (pts[1].0 - pts[0].0).abs() > 100.0
                            && (pts[1].1 - pts[0].1).abs() < 1e-3 =>
                    {
                        Some((*width, *pen))
                    }
                    _ => None,
                })
                .expect("the table's frame")
        };
        let rule_line = |d: &Drawing| -> (f32, Option<Pen>) {
            d.prims
                .iter()
                .zip(&d.pens)
                .zip(&d.owners)
                .find_map(|((p, pen), owner)| match p {
                    Prim::Line { pts, width, closed: false, .. }
                        if *owner == Some(viewport)
                            && pts.len() == 2
                            && (pts[1].0 - pts[0].0).abs() > 100.0
                            && (pts[1].1 - pts[0].1).abs() < 1e-3 =>
                    {
                        Some((*width, *pen))
                    }
                    _ => None,
                })
                .expect("a rule across the table")
        };
        let filled = |d: &Drawing| {
            d.prims
                .iter()
                .zip(&d.owners)
                .any(|(p, owner)| matches!(p, Prim::Fill { color, .. } if *owner == Some(viewport) && *color == Rgb(255, 0, 0)))
        };
        // As before formatting: the built-in lettering (no filled glyphs), the standard rule pens (the frame's Pen::HEAVY),
        // and the zero left empty by suppress_zero.
        let t = table_of(&s.model, Some(id), &sc(&s), None);
        assert_eq!(t.rows[0], ["Living", "48.00 m²", ""], "suppress zero leaves the zero cell empty");
        assert_eq!((t.title_row, t.row), (TITLE_ROW, ROW));
        let d = draw(&s.model, sheet).unwrap();
        let (w, pen) = frame_line(&d);
        assert_eq!(pen, Some(Pen::HEAVY));
        assert!((w - (weights.mm(Pen::HEAVY, true) * DENSITY) as f32).abs() < 1e-3, "{w}");
        assert!(!filled(&d), "the built-in lettering draws no filled glyphs");

        // A text type letters it in its own size and colour, with filled glyphs, and rows as tall as it needs.
        s.execute("schedule", &serde_json::json!({"name": "Room Areas", "text_type": "Red Table"})).unwrap();
        let t = table_of(&s.model, Some(id), &sc(&s), None);
        assert!(t.lettering.is_some() && t.row > ROW, "row {} for a 5 mm type", t.row);
        let d = draw(&s.model, sheet).unwrap();
        assert!(filled(&d), "its glyphs are filled in its colour");
        assert_eq!(frame_line(&d).1, Some(Pen::HEAVY), "the standard frame until a weight is set");

        // `border_pen` draws the frame and the rules in that pen; `border_weight_mm` overrides it with an exact width on paper.
        s.execute("schedule", &serde_json::json!({"name": "Room Areas", "border_pen": 10})).unwrap();
        let d = draw(&s.model, sheet).unwrap();
        let expect = (weights.mm(Pen(10), true) * DENSITY) as f32;
        let (w, pen) = frame_line(&d);
        assert_eq!(pen, Some(Pen(10)));
        assert!((w - expect).abs() < 1e-3, "{w} vs {expect}");
        assert_eq!(rule_line(&d).1, Some(Pen(10)));
        s.execute("schedule", &serde_json::json!({"name": "Room Areas", "border_weight_mm": 0.6})).unwrap();
        let d = draw(&s.model, sheet).unwrap();
        let (w, pen) = frame_line(&d);
        assert_eq!(pen, None, "weighed by its own width, not a pen");
        assert!((w - 0.6 * DENSITY as f32).abs() < 1e-3, "{w}");
        let (w, pen) = rule_line(&d);
        assert_eq!(pen, None);
        assert!((w - 0.6 * DENSITY as f32).abs() < 1e-3, "{w}");

        // `show_zero` shows the zero again.
        s.execute("schedule", &serde_json::json!({"name": "Room Areas", "show_zero": true})).unwrap();
        assert_eq!(table_of(&s.model, Some(id), &sc(&s), None).rows[0][2], "0");
    }

    #[test]
    fn a_schedules_field_formatting_turns_aligns_hides_and_formats_its_table() {
        let mut s = Session::new();
        s.script(
            r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
               room {"point": [4000, 3000], "name": "Living"}
               sheet {"name": "Areas"}
               schedule {"name": "Rooms", "category": "rooms", "fields": [{"name": "Name", "heading": "Room Name Long", "heading_orientation": "vertical", "alignment": "right"}, {"name": "Area", "total": true, "alignment": "center", "format": {"decimals": 1, "show_units": false, "prefix": "~", "suffix": "!"}}, {"name": "Level", "hidden": true}]}
               place {"sheet": "A101", "view": "Rooms", "at": [100, 220]}"#,
        )
        .unwrap();
        let id = s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Schedule(_)).then_some(*id)).unwrap();
        let sc = match s.model.elements.get(id) {
            Some(Element::Schedule(sc)) => sc.clone(),
            other => panic!("expected a schedule, got {other:?}"),
        };
        let t = table_of(&s.model, Some(id), &sc, None);
        // The hidden Level field is out; the area's heading carries the unit its cells leave off.
        assert_eq!(t.headings, ["Room Name Long", "Area (m²)"]);
        assert_eq!(t.rows, [vec!["Living", "~48.0!"], vec!["Total", "~48.0!"]], "the format reaches the totals too");
        assert_eq!(t.alignments, [schedule::Alignment::Right, schedule::Alignment::Center]);
        assert_eq!(t.orientations, [schedule::HeadingOrientation::Vertical, schedule::HeadingOrientation::Horizontal]);
        assert!(t.head > t.row, "the turned heading is taller than a row: {} vs {}", t.head, t.row);
        let vp = s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Viewport(_)).then_some(*id)).unwrap();
        let (view, _) = frame(&s.model, vp).unwrap();
        assert_eq!(view.height as f32, (t.title_row + t.head + t.row_heights.iter().sum::<f32>()).ceil());
        // The sheet draws it without refusing a turned heading or a formatted cell.
        let sheet = s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Sheet(_)).then_some(*id)).unwrap();
        draw(&s.model, sheet).unwrap();
    }

    #[test]
    fn a_schedules_appearance_dresses_zones_geometry_rules_and_conditional_looks() {
        let mut s = Session::new();
        s.script(
            r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
               room {"point": [4000, 3000], "name": "Living"}
               sheet {"name": "Areas"}
               schedule {"name": "Styled Rooms", "category": "rooms", "fields": [{"name": "Name", "width_mm": 30, "heading_alignment": "center"}, {"name": "Area", "total": true, "width_mm": 40, "format": {"decimals": 1, "thousands": true}, "total_format": {"decimals": 0, "prefix": "≈"}}], "appearance": {"heading": {"bold": true, "color": [20, 40, 80], "background": [230, 238, 250]}, "heading_case": "upper", "wrap": true, "stripe": [248, 248, 248], "row_height_mm": 8, "cell_padding_mm": 1.5, "title_visible": false, "rules": {"rows": {"visible": false}, "frame": {"pen": 8}, "columns": {"color": [200, 0, 0]}}}, "conditional": [{"field": "Area", "op": "greater", "value": 0, "text_color": [200, 0, 0], "background": [255, 255, 0], "bold": true}], "total_label": "Sum"}
               place {"sheet": "A101", "view": "Styled Rooms", "at": [100, 220]}"#,
        )
        .unwrap();
        let id = s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Schedule(_)).then_some(*id)).unwrap();
        let sc = match s.model.elements.get(id) {
            Some(Element::Schedule(sc)) => sc.clone(),
            other => panic!("expected a schedule, got {other:?}"),
        };
        let t = table_of(&s.model, Some(id), &sc, None);
        assert!(!t.title_visible && t.title_row == 0.0, "the title is left out");
        assert_eq!(t.headings, ["NAME", "AREA"], "headings upper-cased; the unit stays out while cells carry it");
        assert_eq!(t.widths, [30.0 * DENSITY as f32, 40.0 * DENSITY as f32], "columns have their own widths on paper");
        assert!(t.row_heights[0] >= 8.0 * DENSITY as f32, "a row is at least its own height: {}", t.row_heights[0]);
        assert_eq!(t.rows[0][0], "Living");
        assert_eq!(t.rows[1][0], "Sum", "the totals row's first empty cell takes the custom label");
        assert!(t.rows[1][1].contains("≈48"), "the totals row takes its own format: {}", t.rows[1][1]);
        assert_eq!(t.rows[0][1], "48.0 m²");
        assert_eq!(t.looks[0][1].background, Some([255, 255, 0]), "Area > 0 matches the conditional background");
        assert!(t.looks[0][1].bold && t.looks[0][1].text_color == Some([200, 0, 0]));
        // On the sheet: the zone background, the conditional yellow and the red column rules are drawn, the frame in Pen 8.
        let sheet = s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Sheet(_)).then_some(*id)).unwrap();
        let d = draw(&s.model, sheet).unwrap();
        let vp = s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Viewport(_)).then_some(*id)).unwrap();
        let has_fill = |color: Rgb| {
            d.prims.iter().zip(&d.owners).any(|(p, o)| matches!(p, Prim::Fill { color: c, .. } if *o == Some(vp) && *c == color))
        };
        assert!(has_fill(Rgb(230, 238, 250)), "the heading zone's background");
        assert!(has_fill(Rgb(255, 255, 0)), "the conditional cell's background");
        let frame = d
            .prims
            .iter()
            .zip(&d.pens)
            .zip(&d.owners)
            .find_map(|((p, pen), o)| match p {
                Prim::Line { pts, closed: true, .. } if *o == Some(vp) && pts.len() == 4 => Some(*pen),
                _ => None,
            })
            .unwrap();
        assert_eq!(frame, Some(Pen(8)), "the frame takes the rule's pen");
        assert!(
            d.prims.iter().zip(&d.owners).any(|(p, o)| matches!(p,
            Prim::Line { color, .. } if *o == Some(vp) && *color == Rgb(200, 0, 0))),
            "the column rules take their colour"
        );
    }

    #[test]
    fn columns_take_their_own_text_type_orientation_and_borders_and_title_edges_switch_off() {
        let mut s = Session::new();
        s.script(
            r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
               room {"point": [4000, 3000], "name": "Living"}
               text_type {"name": "Big", "size": 5.0, "color": [255, 0, 0]}
               sheet {"name": "Areas"}
               schedule {"name": "Cols", "category": "rooms", "fields": [{"name": "Name", "text_type": "Big", "heading_orientation": "horizontal", "border_pen": 6, "width_mm": 30}, {"name": "Area", "width_mm": 30}], "appearance": {"heading_orientation": "vertical", "rules": {"title_edges": {"top": false, "left": false, "right": false}}}}
               place {"sheet": "A101", "view": "Cols", "at": [100, 220]}"#,
        )
        .unwrap();
        let id = s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Schedule(_)).then_some(*id)).unwrap();
        let sc = match s.model.elements.get(id) {
            Some(Element::Schedule(sc)) => sc.clone(),
            other => panic!("expected a schedule, got {other:?}"),
        };
        let t = table_of(&s.model, Some(id), &sc, None);
        assert_eq!(
            t.orientations,
            [schedule::HeadingOrientation::Horizontal, schedule::HeadingOrientation::Vertical],
            "a column's own orientation beats the appearance default, another column follows it"
        );
        assert!(t.heading_faces[0].tt.as_ref().is_some_and(|tt| tt.size == 5.0), "Name uses its own text type only");
        assert!(t.heading_faces[1].tt.is_none(), "Area keeps the built-in lettering");
        assert!(t.widths.iter().all(|w| (*w - 30.0 * DENSITY as f32).abs() < 1e-3));
        assert_eq!(t.column_borders[0], ColumnBorders { heading_style: None, cell_style: None, pen: Some(Pen(6)), weight_mm: None });
        let sheet = s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Sheet(_)).then_some(*id)).unwrap();
        let d = draw(&s.model, sheet).unwrap();
        let vp = s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Viewport(_)).then_some(*id)).unwrap();
        assert!(
            !d.prims
                .iter()
                .zip(&d.owners)
                .any(|(p, o)| matches!(p, Prim::Line { pts, closed: true, .. } if *o == Some(vp) && pts.len() == 4)),
            "with the title's top, left and right lines off there is no closed frame"
        );
        assert!(
            d.prims
                .iter()
                .zip(&d.pens)
                .zip(&d.owners)
                .any(|((p, pen), o)| matches!(p, Prim::Line { .. } if *o == Some(vp) && *pen == Some(Pen(6)))),
            "the Name column draws its own border pen"
        );
    }
}
