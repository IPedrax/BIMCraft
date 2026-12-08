//! Sheets: paper with an optional title block, and views placed on it at a scale. A sheet is drawn once,
//! at [`DENSITY`] px per paper mm, as a display list in paper pixels: what the PNG, the PDF and the
//! desktop's sheet view show. Each view on it is drawn as its own view draws it, moved onto the
//! paper and made the viewport's to pick, and titled under it; a section's picture of what lies
//! beyond, and the 3D view's, go in as images. A schedule is a ruled table under its title, the
//! size its lettering makes it. Text notes go on the paper itself.

use std::borrow::Cow;

use bimcraft_i18n::msg;

use crate::geom::P2;
use crate::graphics::{self, Look};
use crate::language::Language;
use crate::model::{Element, Guid, Id, Key, Model, Schedule, Sheet, Viewport};
use crate::pen::Pen;
use crate::render::{self, Drawing, PAPER, Part, Prim, Rgb, View};
use crate::{font, schedule, table, view3d};

pub(crate) mod detail;
mod panel;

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
    framing_in(m, &Work::new(), view, scale)
}

/// What a sheet's sections and elevations ask of the whole model, made once a sheet when the first asks.
type Work = std::cell::OnceCell<render::SectionWork>;

/// [`framing`], a section's of `work`.
fn framing_in(m: &Model, work: &Work, view: impl Key, scale: f64) -> Option<View> {
    let k = DENSITY / scale;
    let view = m.guid(view);
    let angle = render::view_angle(m, view);
    let pts: Vec<P2> = match m.elements.get(view)? {
        // A plan turned to true north takes the paper it turned takes: its points as they lie on the sheet.
        Element::Level(_) | Element::PlanView(_) => render::plan_extent(m, view).into_iter().map(|p| turn(p, angle)).collect(),
        Element::Section(_) | Element::Elevation(_) => {
            render::section_extent(m, work.get_or_init(|| render::SectionWork::new(m)), view, k, 1.0)?.to_vec()
        }
        Element::DetailView(_) => render::detail_extent(m, view)?.into_iter().map(|p| turn(p, angle)).collect(),
        Element::Schedule(sc) => {
            let (width, height) = table_size(&sc.name, &table_of(m, m.elements.id(view), sc));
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
        Element::View3D(v) => {
            let cam = view3d::camera_in(m, v.azimuth, v.elevation, k, ROOM * DENSITY, &Look::of(m, view));
            return Some(View { angle: 0.0, scale: k, cx: 0.0, cy: 0.0, width: cam.width, height: cam.height });
        }
        _ => return None,
    };
    let (lo, hi) = match pts.first() {
        Some(&first) => pts.iter().fold((first, first), |(lo, hi), p| (P2(lo.0.min(p.0), lo.1.min(p.1)), P2(hi.0.max(p.0), hi.1.max(p.1)))),
        None => (P2(-5000.0, -5000.0), P2(5000.0, 5000.0)),
    };
    let side = |d: f64| ((d * k + 2.0 * ROOM * DENSITY).ceil().clamp(1.0, f64::from(u32::MAX))) as u32;
    let c = turn(P2((lo.0 + hi.0) / 2.0, (lo.1 + hi.1) / 2.0), -angle);
    Some(View { angle, scale: k, cx: c.0, cy: c.1, width: side(hi.0 - lo.0), height: side(hi.1 - lo.1) })
}

/// `p` turned `angle` degrees counter-clockwise about the origin.
fn turn(p: P2, angle: f64) -> P2 {
    let (sin, cos) = angle.to_radians().sin_cos();
    P2(p.0 * cos - p.1 * sin, p.0 * sin + p.1 * cos)
}

/// How much paper view `view` takes at 1 : `scale`, mm.
pub fn size(m: &Model, view: impl Key, scale: f64) -> Option<P2> {
    framing(m, view, scale).map(|v| P2(f64::from(v.width) / DENSITY, f64::from(v.height) / DENSITY))
}

/// How much paper schedule `sc` takes, mm: its own table's size, for one not yet in the model (a
/// built-in schedule dragged onto a sheet before it becomes the project's).
pub fn schedule_size(m: &Model, sc: &Schedule) -> P2 {
    let (width, height) = table_size(&sc.name, &table_of(m, None, sc));
    P2(f64::from(width) / DENSITY, f64::from(height) / DENSITY)
}

/// The title block of sheet `sheet` on its paper, mm: its bottom left and top right corners, as it
/// is drawn; none where the sheet has no title block.
pub fn title_frame(m: &Model, sheet: impl Key) -> Option<[P2; 2]> {
    title_frame_of(m, m.sheet(sheet)?)
}

/// The border drawn round sheet `sheet`, mm: its bottom left and top right corners, as the title
/// block draws it; none where the sheet has no title block (and so no border).
pub fn border_frame(m: &Model, sheet: impl Key) -> Option<[P2; 2]> {
    border_frame_of(m, m.sheet(sheet)?)
}

/// [`border_frame`], a sheet there.
fn border_frame_of(m: &Model, sh: &Sheet) -> Option<[P2; 2]> {
    if sh.has_no_title_block() {
        return None;
    }
    let paper = sh.paper()?;
    let margins = m.standard().sheet_margins(&sh.size);
    Some([P2(margins.left, margins.bottom), P2(paper.0 - margins.right, paper.1 - margins.top)])
}

/// [`title_frame`], a sheet there.
fn title_frame_of(m: &Model, sh: &Sheet) -> Option<[P2; 2]> {
    if sh.has_no_title_block() {
        return None;
    }
    let paper = sh.paper()?;
    let margins = m.standard().sheet_margins(&sh.size);
    let right = paper.0 - margins.right;
    Some(match m.title_block_of(sh) {
        Some((_, t)) => [P2(right - t.width, margins.bottom), P2(right, margins.bottom + t.height)],
        None => [
            P2(right - margins.title_width.min(paper.0 - margins.left - margins.right), margins.bottom),
            P2(right, margins.bottom + margins.title_height),
        ],
    })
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

/// A placed view's scale when none is given: its own, or, for an unscaled 3D view, the finest
/// offered project scale from the default up at which [`spot`] finds it and its title a place in the
/// sheet's room, clear of the views there and the title block (or in the title block's drawing
/// area). If none fits, use the coarsest offered scale. Assigned view and template scales are kept.
pub fn default_scale(m: &Model, sheet: impl Key, view: impl Key, angle: f64) -> f64 {
    let own = graphics::scale_of(m, view);
    let assigned = graphics::graphics_of(m, view).is_some_and(|g| g.resolved(m).scale.is_some());
    if assigned || !matches!(m.elements.get(view), Some(Element::View3D(_))) {
        return own;
    }
    let sheet = m.guid(sheet);
    let mut scales: Vec<f64> = m.units.scales().iter().copied().filter(|n| *n >= own).collect();
    scales.sort_by(f64::total_cmp);
    scales.iter().copied().find(|n| free_spot(m, sheet, view, *n, angle, None).is_some()).or_else(|| scales.last().copied()).unwrap_or(own)
}

/// Viewport `id`'s view frame, and where that frame's top left corner sits in its sheet's drawing,
/// px: a point `p` of the view is at `frame.px(p)` plus that corner.
pub fn frame(m: &Model, id: impl Key) -> Option<(View, (f32, f32))> {
    frame_in(m, &Work::new(), id)
}

/// Viewport `id`'s four corners on its paper, mm, turned about its `at` as it is: top left, top right,
/// bottom right, bottom left of the plain frame. None when it isn't a viewport or its view can't be framed.
pub fn corners(m: &Model, id: impl Key) -> Option<[P2; 4]> {
    let Some(Element::Viewport(vp)) = m.elements.get(id) else { return None };
    let P2(w, h) = size(m, vp.view, vp.scale)?;
    let (sin, cos) = crate::render::sin_cos_degrees(vp.angle);
    let (sin, cos) = (f64::from(sin), f64::from(cos));
    let at = |(x, y): (f64, f64)| P2(vp.at.0 + x * cos - y * sin, vp.at.1 + x * sin + y * cos);
    let (w, h) = (w / 2.0, h / 2.0);
    Some([at((-w, h)), at((w, h)), at((w, -h)), at((-w, -h))])
}

/// [`frame`], a section's of `work`.
fn frame_in(m: &Model, work: &Work, id: impl Key) -> Option<(View, (f32, f32))> {
    let Some(Element::Viewport(vp)) = m.elements.get(id) else { return None };
    let view = framing_in(m, work, vp.view, vp.scale)?;
    let (x, y) = page(m.sheet(vp.sheet)?.paper()?).px(vp.at);
    Some((view, (x - view.width as f32 / 2.0, y - view.height as f32 / 2.0)))
}

/// Clearance between automatically placed views and the title block, mm.
const GAP: f64 = 10.0;
/// Room under a view for its name, rule and scale, mm. Schedules have their title inside the table.
const UNDER: f64 = 15.0;

fn viewport_title(m: &Model, view: impl Key, detail_number: Option<u64>) -> Cow<'_, str> {
    let name = m.view_name(view).unwrap_or_default();
    detail_number.map_or(Cow::Borrowed(name), |n| Cow::Owned(format!("{n} {name}")))
}

/// The complete view and title on paper: left, bottom, right and top relative to the view's centre. `angle` is the
/// viewport's turn, counter-clockwise about its centre.
fn footprint(m: &Model, view: impl Key, scale: f64, angle: f64, detail_number: Option<u64>) -> Option<[f64; 4]> {
    let P2(w, h) = size(m, view, scale)?;
    let (s, c) = crate::render::sin_cos_degrees(angle);
    let (s, c) = (f64::from(s).abs(), f64::from(c).abs());
    let (w2, h2) = (w / 2.0, h / 2.0);
    let (across, up) = (w2 * c + h2 * s, w2 * s + h2 * c);
    if matches!(m.elements.get(view), Some(Element::Schedule(_))) {
        return Some([-across, -up, across, up]);
    }
    let name = viewport_title(m, view, detail_number);
    // Lettering uppercases the name while drawing it (a character may expand to more than one).
    let name_width = f64::from(font::width(&name.to_uppercase(), (3.0 * DENSITY) as f32)) / DENSITY;
    let rule = f64::from(font::width(&name, (3.0 * DENSITY) as f32)) / DENSITY + 10.0;
    let scale_width = f64::from(font::width(&m.units.scale(scale), (2.0 * DENSITY) as f32)) / DENSITY;
    Some([-across, -up - UNDER, across.max(-across + ROOM + name_width.max(rule).max(scale_width)), up])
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

/// The [`Room`] of sheet `sheet`, an A3 of the built-in title block for anything else.
fn room(m: &Model, sheet: impl Key) -> Room {
    let sh = m.sheet(sheet);
    let size_name = sh.map(|s| s.size.as_str()).unwrap_or("A3");
    let paper = sh.and_then(Sheet::paper).unwrap_or(P2(420.0, 297.0));
    let margins = m.standard_margins(size_name);
    let own = sh.and_then(|s| m.title_block_of(s)).map(|(_, t)| t);
    if let Some([lo, hi]) = own.and_then(|t| t.drawing_area) {
        return Room { inside: [lo.0, lo.1, hi.0, hi.1], title: None, middle: (lo + hi) * 0.5, paper };
    }
    // The title block in the border's bottom right corner: the project's the sheet names, else the built-in one.
    let right = paper.0 - margins.right;
    let title = match sh {
        Some(sh) => title_frame_of(m, sh).map(|[lo, hi]| [lo.0, lo.1, hi.0, hi.1]),
        // No sheet: an A3's built-in title box, as `paper` and the standard above say.
        None => Some([
            right - margins.title_width.min(paper.0 - margins.left - margins.right),
            margins.bottom,
            right,
            margins.bottom + margins.title_height,
        ]),
    };
    // The first view stands in the middle of the border, above the title block.
    let above = title.map_or(margins.bottom, |t| t[3]);
    Room {
        inside: [margins.left + 5.0, margins.bottom + 5.0, right - 5.0, paper.1 - margins.top - 5.0],
        title,
        middle: P2((margins.left + right) / 2.0, (above + paper.1 - margins.top) / 2.0),
        paper,
    }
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
    spot_with_title(m, m.guid(sheet), view, scale, angle, None)
}

fn spot_with_title(m: &Model, sheet: Guid, view: impl Key, scale: f64, angle: f64, detail_number: Option<u64>) -> P2 {
    free_spot(m, sheet, view, scale, angle, detail_number).unwrap_or_else(|| {
        // Keep overflow backgrounds wholly beyond the paper so they cannot erase its border or title block.
        let Room { middle, paper, inside, .. } = room(m, sheet);
        let right = placed(m, sheet).iter().map(|b| b[2]).reduce(f64::max).unwrap_or(inside[2]);
        P2(right.max(paper.0) + GAP - footprint(m, view, scale, angle, detail_number).unwrap_or([0.0; 4])[0], middle.1)
    })
}

/// The footprints of the views on sheet `sheet`, where they stand.
fn placed(m: &Model, sheet: Guid) -> Vec<[f64; 4]> {
    m.on_sheet(sheet)
        .into_iter()
        .filter_map(|id| match m.elements.get(id) {
            Some(Element::Viewport(v)) if v.sheet == sheet => Some(moved(footprint(m, v.view, v.scale, v.angle, v.detail_number)?, v.at)),
            _ => None,
        })
        .collect()
}

/// [`spot`] when it finds view `view` at 1 : `scale` a place in the sheet's room; none when the view must go off the paper.
fn free_spot(m: &Model, sheet: Guid, view: impl Key, scale: f64, angle: f64, detail_number: Option<u64>) -> Option<P2> {
    let Room { inside: [west, south, east, north], title, middle, .. } = room(m, sheet);
    let taken = footprint(m, view, scale, angle, detail_number).unwrap_or([0.0; 4]);
    let placed = placed(m, sheet);
    let reserved: Vec<[f64; 4]> = placed.iter().copied().chain(title).collect();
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
pub fn automatic_center(
    m: &Model,
    sheet: impl Key,
    view: impl Key,
    scale: f64,
    angle: f64,
    detail_number: Option<u64>,
) -> Result<P2, String> {
    let sheet = m.guid(sheet);
    let area = m.sheet(sheet).and_then(|s| m.title_block_of(s)).and_then(|(_, t)| t.drawing_area);
    if let Some([lo, hi]) = area {
        let b = footprint(m, view, scale, angle, detail_number)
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
    Ok(spot_with_title(m, sheet, view, scale, angle, detail_number))
}

/// What to say of view `view` at 1 : `scale` standing at `at` on sheet `sheet` when it, or its title, reaches past
/// the paper's edge: nothing when the paper holds it.
#[allow(clippy::too_many_arguments)]
pub fn off_paper(m: &Model, sheet: impl Key, view: impl Key, scale: f64, at: P2, angle: f64, detail_number: Option<u64>) -> Option<String> {
    let Room { paper, .. } = room(m, sheet);
    let b = moved(footprint(m, view, scale, angle, detail_number)?, at);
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

/// Keep lettering at its usual height, or shrink it to its title-block cell's width, mm.
fn fitted_height(text: &str, height: f64, width: f64) -> f64 {
    let taken = f64::from(font::width(text, (height * DENSITY) as f32)) / DENSITY;
    if taken > width { height * width / taken } else { height }
}

/// `text` lettered `height` mm tall, its right end at `at`.
fn right(d: &mut Drawing, text: &str, at: P2, height: f64) {
    let h = (height * DENSITY) as f32;
    let (x, y) = d.view.px(at);
    d.text(text, (x - font::width(text, h) / 2.0, y), h, INK);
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

/// The border, filing margin on the left and borders on the other sides, and the title
/// box in the bottom right corner, adapted to `std`: the project, the sheet's name, its scale, and its number. A sheet that
/// names a title block of the project's has that one there instead, its fields filled in; one with none
/// ([`crate::titleblock::NONE`]) has nothing of it, border and folding marks included, for one drawn on the sheet itself.
fn title_block(d: &mut Drawing, m: &Model, id: impl Key, paper: P2, views: &[&Viewport]) {
    let Some(sheet) = m.sheet(id).filter(|sh| !sh.has_no_title_block()) else { return };
    let project = &m.name;
    let margins = m.standard_margins(&sheet.size);
    let rect = |a: P2, b: P2| vec![a, P2(b.0, a.1), b, P2(a.0, b.1)];
    let template = m.title_block_of(sheet).map(|(_, t)| t);
    if !template.is_some_and(|t| t.template_border)
        && let Some([lo, hi]) = border_frame_of(m, sheet)
    {
        d.line(&rect(lo, hi), Pen::BORDER, INK, true);
    }
    if let Some(tb) = template {
        let at = P2(paper.0 - margins.right - tb.width, margins.bottom);
        let scale = scale_value(views, m.language, m.units);
        crate::titleblock::draw(d, tb, at, &crate::titleblock::values(m, id, &scale), &m.images);
        if margins.folding_marks {
            draw_folding_marks(d, paper, &sheet.size, margins);
        }
        return;
    }
    let width = margins.title_width.min(paper.0 - margins.left - margins.right);
    let height = margins.title_height;
    let (x0, x1, y0, y1) = (paper.0 - margins.right - width, paper.0 - margins.right, margins.bottom, margins.bottom + height);
    d.line(&rect(P2(x0, y0), P2(x1, y1)), Pen::BORDER, INK, true);
    d.line(&[P2(x0, y0 + 26.0), P2(x1, y0 + 26.0)], Pen::PROJECTION, INK, false);
    d.line(&[P2(x1 - 50.0, y0), P2(x1 - 50.0, y0 + 26.0)], Pen::PROJECTION, INK, false);
    // Measure the capitals that are drawn, including expansions such as ß to SS.
    let (project, name, scale, number) = (
        project.to_uppercase(),
        sheet.name.to_uppercase(),
        scale_note(views, m.language, m.units).to_uppercase(),
        sheet.number.to_uppercase(),
    );
    left(d, &project, P2(x0 + 4.0, y0 + 33.0), fitted_height(&project, 5.0, width - 8.0));
    // Right of the project, what its information says of the client, and its number, status and issue date.
    if let Some((_, info)) = m.project_info() {
        let client = info.client.to_uppercase();
        right(d, &client, P2(x1 - 4.0, y0 + 36.0), fitted_height(&client, 2.5, width / 2.0));
        let said: Vec<&str> =
            [&info.number, &info.status, &info.issue_date].into_iter().map(String::as_str).filter(|t| !t.is_empty()).collect();
        let said = said.join("   ").to_uppercase();
        right(d, &said, P2(x1 - 4.0, y0 + 30.0), fitted_height(&said, 2.0, width / 2.0));
    }
    left(d, &name, P2(x0 + 4.0, y0 + 17.0), fitted_height(&name, 3.5, width - 58.0));
    left(d, &scale, P2(x0 + 4.0, y0 + 7.0), fitted_height(&scale, 2.0, width - 58.0));
    let number_height = (fitted_height(&number, 7.0, 42.0) * DENSITY) as f32;
    let at = d.view.px(P2(x1 - 25.0, y0 + 13.0));
    d.text(&number, at, number_height, INK);

    if margins.folding_marks {
        draw_folding_marks(d, paper, &sheet.size, margins);
    }
}

/// A schedule's table: its headings; its rows' cells as shown, its totals' last; each column's
/// width, px; and whether it has totals.
struct Table {
    headings: Vec<String>,
    rows: Vec<Vec<String>>,
    widths: Vec<f32>,
    totals: bool,
}

fn table_of(m: &Model, view: Option<Id>, sc: &Schedule) -> Table {
    let empty = schedule::Table { columns: Vec::new(), rows: Vec::new(), ids: Vec::new(), totals: None };
    let kept = schedule::table_kept(m, view, sc).ok();
    let t = kept.as_deref().unwrap_or(&empty);
    let said = |c: &schedule::Column, v: &serde_json::Value| {
        let s = schedule::shown_style(
            schedule::Show {
                units: m.units,
                display: &m.display,
                decimals: m.decimals,
                show_units: true,
                signs: m.signs.clone(),
                rounding: m.rounding,
            },
            c.kind,
            v,
        );
        if v.is_boolean() { m.language.word(&s).to_string() } else { s }
    };
    let mut rows: Vec<Vec<String>> = t.rows.iter().map(|r| r.iter().zip(&t.columns).map(|(v, c)| said(c, v)).collect()).collect();
    if let Some(totals) = &t.totals {
        let mut row: Vec<String> = totals.iter().zip(&t.columns).map(|(v, c)| said(c, v)).collect();
        if let Some(first) = row.first_mut().filter(|f| f.is_empty()) {
            *first = m.language.word("Total").to_string();
        }
        rows.push(row);
    }
    let headings: Vec<String> = t
        .columns
        .iter()
        .map(|c| {
            schedule::heading_shown(
                m.units,
                &m.display,
                true,
                &schedule::Column { heading: m.language.word(&c.heading).to_string(), kind: c.kind },
            )
        })
        .collect();
    let widths = (0..headings.len())
        .map(|i| {
            let widest = headings.get(i).map_or(0.0, |c| font::width(c, CELL_TEXT));
            rows.iter().filter_map(|r| r.get(i)).map(|c| font::width(c, CELL_TEXT)).fold(widest, f32::max) + 2.0 * PAD
        })
        .collect();
    Table { headings, rows, widths, totals: t.totals.is_some() }
}

fn table_size(name: &str, t: &Table) -> (u32, u32) {
    let width = t.widths.iter().sum::<f32>().max(2.0 * PAD + font::width(name, TITLE_TEXT));
    (width.ceil() as u32, (TITLE_ROW + ROW * (t.rows.len() + 1) as f32).ceil() as u32)
}

/// Schedule `sc` as a ruled table from its top left corner at `(x, y)` px: its title, then its
/// headings and its rows, a column each, its totals under a heavier rule.
fn table(d: &mut Drawing, m: &Model, view: Option<Id>, sc: &Schedule, (x, y): (f32, f32)) {
    let t = table_of(m, view, sc);
    let (w, h) = table_size(&sc.name, &t);
    // On whole pixels, so its rules come out crisp.
    let (x, y, w, h) = (x.round(), y.round(), w as f32, h as f32);
    let rule = |d: &mut Drawing, a: (f32, f32), b: (f32, f32), pen: Pen| {
        d.stroke(vec![a, b], pen, INK, None, false);
    };
    d.stroke(vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h)], Pen::HEAVY, INK, None, true);
    d.text(&sc.name, (x + w / 2.0, y + TITLE_ROW / 2.0), TITLE_TEXT, INK);
    let top = y + TITLE_ROW;
    rule(d, (x, top), (x + w, top), Pen::PROJECTION);
    let last = t.rows.len();
    for (i, cells) in std::iter::once(&t.headings).chain(&t.rows).enumerate() {
        let row = top + ROW * i as f32;
        if i > 0 {
            rule(d, (x, row), (x + w, row), if i == 1 || (t.totals && i == last) { Pen::MEDIUM } else { Pen::FINE });
        }
        let mut left = x;
        for (text, width) in cells.iter().zip(&t.widths) {
            d.text(text, (left + PAD + font::width(text, CELL_TEXT) / 2.0, row + ROW / 2.0), CELL_TEXT, INK);
            left += width;
        }
    }
    let mut left = x;
    for width in t.widths.iter().take(t.widths.len().saturating_sub(1)) {
        left += width;
        rule(d, (left, top), (left, y + h), Pen::FINE);
    }
}

/// The scale a sheet's title box gives, in `language` and named as `units` name it: its views', when they share one.
fn scale_note(views: &[&Viewport], language: Language, units: crate::units::Units) -> String {
    match views.split_first() {
        None => String::new(),
        Some((first, rest)) if rest.iter().all(|v| v.scale == first.scale) => {
            format!("{} {}", language.word(msg!("SCALE")), units.scale(first.scale))
        }
        Some(_) => language.word(msg!("SCALE AS INDICATED")).into(),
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

/// What each field of sheet `id`'s title block says, by key: [`crate::titleblock::values`], its scale as its title box gives it.
pub fn title_values(m: &Model, id: impl Key) -> std::collections::BTreeMap<String, String> {
    let guid = m.guid(id);
    let scaled: Vec<&Viewport> = m
        .on_sheet(id)
        .into_iter()
        .filter_map(|v| match m.elements.get(v) {
            Some(Element::Viewport(vp)) if vp.sheet == guid && !matches!(m.elements.get(vp.view), Some(Element::Schedule(_))) => Some(vp),
            _ => None,
        })
        .collect();
    crate::titleblock::values(m, id, &scale_value(&scaled, m.language, m.units))
}

/// View `id` drawn into `d` in its frame `view`, whose top left corner is at `(ox, oy)` of `d`: a plan's or a section's lines,
/// a section's and a 3D view's pictures, or a schedule's table; its own title left out (a sheet titles it under the frame).
/// Whether it takes a title under its frame (a schedule's is its first row); none when it is no view a sheet holds. `drawn`
/// gets the place in `d` of each primitive an element of the view draws, and the element, which `d` doesn't own (a sheet's
/// viewport does).
#[allow(clippy::too_many_arguments)]
fn view_into(
    d: &mut Drawing,
    m: &Model,
    work: &Work,
    scene: &mut Option<view3d::Scene>,
    id: crate::ids::Guid,
    view: View,
    (ox, oy): (f32, f32),
    drawn: &mut Vec<(usize, Id)>,
    projection: Option<(Prim, Drawing)>,
) -> Option<bool> {
    let inner = match m.elements.get(id) {
        Some(Element::Level(_) | Element::PlanView(_)) => render::draw_at(m, id, view, 1.0),
        Some(Element::Section(_) | Element::Elevation(_)) if projection.is_some() => {
            let (background, drawing) = projection?;
            d.push(background.moved(ox, oy));
            drawing
        }
        Some(Element::Section(_) | Element::Elevation(_)) => {
            // Its regions keep the ink of this very picture.
            let w = work.get_or_init(|| render::SectionWork::new(m));
            let img = render::section_picture_in(m, w, id, view, &[]);
            let drawing = match &img {
                Some(img) => render::section_at_over_in(m, w, id, view, 1.0, img),
                None => render::section_at(m, id, view, 1.0),
            };
            if let Some(img) = img {
                d.push(Prim::Image { at: (ox, oy), width: img.width, height: img.height, rgba: img.rgba, ink: false, angle: 0.0 });
            }
            drawing
        }
        // A detail of a plan is drawn as the plan is, cropped to its region.
        Some(Element::DetailView(_)) if m.plan_level(id).is_some() => render::detail_at(m, id, view, 1.0),
        // A detail of a section or an elevation goes over the picture of what lies beyond its fragment.
        Some(Element::DetailView(_)) => {
            let w = work.get_or_init(|| render::SectionWork::new(m));
            let img = render::section_picture_in(m, w, id, view, &[]);
            let drawing = match &img {
                Some(img) => render::section_at_over_in(m, w, id, view, 1.0, img),
                None => render::section_at(m, id, view, 1.0),
            };
            if let Some(img) = img {
                d.push(Prim::Image { at: (ox, oy), width: img.width, height: img.height, rgba: img.rgba, ink: false, angle: 0.0 });
            }
            drawing
        }
        // Its title is its first row; it has no view title under it.
        Some(Element::Schedule(sc)) => {
            table(d, m, m.elements.id(id), sc, (ox, oy));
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
        Some(Element::View3D(v)) => {
            let look = Look::of(m, id);
            let cam = view3d::camera_of(m, v, view.scale, ROOM * DENSITY, &look);
            let mut img = scene.get_or_insert_with(|| view3d::Scene::new(m)).render_in(&cam, &[], &look);
            // What its section box cuts, filled.
            if look.section_box().is_some() {
                img.capped(&cam, &view3d::CapSource::new(m).caps_in(m, m.elements.id(id), &look), &[], &look);
            }
            d.push(Prim::Image { at: (ox, oy), width: img.width, height: img.height, rgba: img.rgba, ink: false, angle: 0.0 });
            // Its dimensions, over the picture: lines of the sheet's, at paper size.
            let mut inner = Drawing::new(view);
            for mk in crate::dims3d::marks(m, id, &cam, &look, DENSITY) {
                inner.own(Some(mk.owner));
                inner.push(Prim::Line { pts: mk.pts, width: mk.width, color: mk.color, dash: None, closed: false });
            }
            inner
        }
        _ => return None,
    };
    for note in inner.notes {
        if d.notes.len() < 32 && !d.notes.contains(&note) {
            d.notes.push(note);
        }
    }
    // Its own title, owned by no element, gives way to the viewport's.
    for ((prim, owner), part) in inner.prims.into_iter().zip(inner.owners).zip(inner.parts) {
        if let Some(owner) = owner {
            drawn.push((d.prims.len(), owner));
            d.part(part);
            d.push(prim.moved(ox, oy));
        }
    }
    Some(true)
}

/// View `id` on paper of its own at 1 : `scale`, as a sheet would hold it: its frame, [`DENSITY`] px to the paper's mm, with
/// what it shows and its pictures; no title. None when it is no view a sheet holds, or one with nothing to frame.
pub fn draw_view(m: &Model, id: impl Key, scale: f64) -> Option<Drawing> {
    let work = Work::new();
    let view = framing_in(m, &work, id, scale)?;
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
    view_into(&mut d, m, &work, &mut scene, guid, view, (0.0, 0.0), &mut drawn, None)?;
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
    draw_with_projection(m, id, false).ok().flatten().map(|(d, _)| d)
}

type SheetDrawing = (Drawing, Vec<(usize, Id)>);

/// Draw the sheet and track its primitive owners, optionally tracing vector projection in placed sections and elevations.
/// A trace that exceeds its budget fails the sheet with the viewport's id instead of returning a partial drawing.
pub(crate) fn draw_with_projection(m: &Model, id: impl Key, traced: bool) -> Result<Option<SheetDrawing>, Id> {
    let Some(paper) = m.sheet(id).and_then(|sheet| sheet.paper()) else { return Ok(None) };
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
    // Schedules keep their own size: no scale of theirs.
    let scaled: Vec<&Viewport> = views
        .iter()
        .filter(|(_, v)| !matches!(m.elements.get(v.view), Some(Element::Schedule(_) | Element::PanelSchedule(_))))
        .map(|(_, v)| *v)
        .collect();
    title_block(&mut d, m, id, paper, &scaled);
    let mut scene = None;
    let mut drawn = Vec::new();
    let work = Work::new();
    for (vid, vp) in views {
        let Some((view, (ox, oy))) = frame_in(m, &work, vid) else { continue };
        d.own(Some(vid));
        // Paper under it, its own: a click anywhere over a view picks it.
        let (w, h) = (view.width as f32, view.height as f32);
        let middle = (ox + w / 2.0, oy + h / 2.0);
        let start = d.prims.len();
        d.push(Prim::Fill { rings: vec![vec![(ox, oy), (ox + w, oy), (ox + w, oy + h), (ox, oy + h)]], color: PAPER });
        // A schedule's title is its first row; it has no view title under it.
        let projection = if traced && matches!(m.elements.get(vp.view), Some(Element::Section(_) | Element::Elevation(_))) {
            render::section_trace(m, work.get_or_init(|| render::SectionWork::new(m)), vp, view).map_err(|_| vid)?
        } else {
            None
        };
        let titled = view_into(&mut d, m, &work, &mut scene, vp.view, view, (ox, oy), &mut drawn, projection);
        // The view and its paper turn about its middle; its title, drawn after, stays horizontal.
        d.rotate_from(start, middle, vp.angle);
        if titled != Some(true) {
            continue;
        }
        d.part(Part::Projection);
        // The title, under the turned frame's bounds: the view's name over a line, its scale under that.
        let name = viewport_title(m, vp.view, vp.detail_number);
        let (x, y) = if vp.angle == 0.0 {
            let corner = d.view.mm((ox, oy + view.height as f32));
            (corner.0 + ROOM, corner.1)
        } else {
            let (w_mm, h_mm) = (f64::from(view.width) / DENSITY, f64::from(view.height) / DENSITY);
            let (sin, cos) = crate::render::sin_cos_degrees(vp.angle);
            let (sin, cos) = (f64::from(sin).abs(), f64::from(cos).abs());
            let (across, up) = (w_mm / 2.0 * cos + h_mm / 2.0 * sin, w_mm / 2.0 * sin + h_mm / 2.0 * cos);
            (vp.at.0 - across + ROOM, vp.at.1 - up)
        };
        left(&mut d, &name, P2(x, y - 5.0), 3.0);
        let line = f64::from(font::width(&name, (3.0 * DENSITY) as f32)) / DENSITY + 10.0;
        d.line(&[P2(x, y - 8.0), P2(x + line, y - 8.0)], Pen::MEDIUM, INK, false);
        left(&mut d, &m.units.scale(vp.scale), P2(x, y - 11.0), 2.0);
    }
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
            render::detail_members(&mut d, m, &r.members(m));
        }
        if let Element::Text(n) = e
            && n.view == guid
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
            table::draw(&mut d, m, t);
        }
        if let Element::DetailLine(l) = e
            && l.view == guid
        {
            d.own(Some(nid));
            render::detail_line(&mut d, m, l);
        }
    }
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
            let (d, drawn) = draw_with_projection(&s.model, sheet, true).unwrap().unwrap();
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
    fn traced_sheet_returns_the_edge_cap_error() {
        let mut s = Session::new();
        run(&mut s, "type", json!({"category": "column", "name": "Strip", "width": 20, "depth": 100}));
        // At 1:50, each of the 140 isolated strips contributes two 3700-pixel sides, exceeding the million-edge cap.
        for i in 0..140 {
            run(&mut s, "column", json!({"at": [40 * i, 500], "type": "Strip", "height": 37000}));
        }
        let sec = run(&mut s, "section", json!({"start": [-500, 0], "end": [6100, 0]}))["id"].as_u64().unwrap();
        let (sheet, vp) = traced_fixture_sheet(&mut s, sec);
        assert!(draw_with_projection(&s.model, sheet, false).unwrap().is_some());
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("over-budget.pdf");
        let p = json!({"format": "pdf", "view": sheet, "path": path, "pdf": {"vector_projected_edges": true}});
        let error = s.execute("export", &p).unwrap_err();
        assert!(error.contains(&format!("viewport {vp} exceeded the projected edge trace budget")), "{error}");
        assert!(!path.exists());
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
            let (d, drawn) = draw_with_projection(&s.model, sheet, true).unwrap().unwrap();
            let (v, (ox, oy)) = frame(&s.model, vp).unwrap();
            let [inside, outside] = [1500.0, 2700.0].map(|x| P2(x, 1300.0)).map(|p| v.px(p)).map(|(x, y)| (x + ox, y + oy));
            assert!(drawn.iter().any(|&(i, id)| id == owner && matches!(&d.prims[i], Prim::Line { pts, color: Rgb(255, 0, 0), .. }
                if pts.windows(2).any(|p| p[0].0.min(p[1].0) < inside.0 && p[0].0.max(p[1].0) > inside.0 && (p[0].1 - inside.1).abs() < 2.0))));
            let png = png(&d).unwrap();
            assert_eq!(pixel(&png, inside), (0, 0, 255));
            assert_eq!(pixel(&png, outside), if masking { (0, 0, 255) } else { (255, 0, 0) });
        }
    }

    #[test]
    fn sheets_draw_a_title_block_and_their_views_at_scale() {
        let mut s = Session::new();
        s.script(
            r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
               sheet {"name": "Plans"}
               place {"sheet": "A101", "view": 100000}"#,
        )
        .unwrap();
        // Walls 3 to 6, the sheet 7, its viewport 8.
        let d = draw(&s.model, 100006).unwrap();
        let png = png(&d).unwrap();
        let dark = |at: (f32, f32)| {
            let (r, g, b) = pixel(&png, at);
            r < 120 && g < 120 && b < 120
        };
        assert!(dark(d.view.px(P2(20.0, 150.0))), "the border, 20 mm in from the left");
        assert!(dark(d.view.px(P2(415.0 - 5.0, 10.0))) || dark(d.view.px(P2(410.0, 10.0))), "the border's bottom right");
        // The plan at 1 : 100, where the viewport puts it: a wall in poché.
        let (v, (ox, oy)) = frame(&s.model, 100007).unwrap();
        let at = |p: P2| {
            let (x, y) = v.px(p);
            (x + ox, y + oy)
        };
        assert_eq!(pixel(&png, at(P2(4000.0, 0.0))), (POCHE.0, POCHE.1, POCHE.2));
        assert!((v.scale - DENSITY / 100.0).abs() < 1e-12, "1 : 100");
        // What a viewport draws is the viewport's to pick; the title block is the sheet's.
        assert_eq!(d.pick(at(P2(4000.0, 0.0)), 2.0), Some(100007));
        assert_eq!(d.pick(d.view.px(P2(20.0, 150.0)), 2.0), Some(100006));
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
        assert_eq!(title_values(&s.model, sheet).get("SCALE").map(String::as_str), Some("1 : 50"));
        // One placed at a scale of its own keeps it: its view's scale no longer moves it.
        let (section, pinned) = vp(&s, "Section 1");
        assert_eq!((pinned.scale, pinned.follow_scale), (50.0, false), "told a scale of its own");
        s.execute("scale", &serde_json::json!({"view": "Section 1", "scale": 20})).unwrap();
        let (_, kept) = vp(&s, "Section 1");
        assert_eq!(kept.scale, 50.0, "it keeps the scale it was placed at");
        assert_eq!(paper(&s, section), size(&s.model, s.model.elements.id(kept.view).unwrap(), 50.0).unwrap());
        let sheet = s.model.sheet_numbered("A102").unwrap();
        assert_eq!(title_values(&s.model, sheet).get("SCALE").map(String::as_str), Some("1 : 50"));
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
        let t = table_of(&s.model, Some(id), &sc);
        assert_eq!(t.headings, ["Name", "Area", "Big"]);
        assert_eq!(t.rows, [vec!["Living", "48.00 m²", "Yes"], vec!["Total", "48.00 m²", ""]]);
        assert!(t.totals);
        // A row more than its rows and headings: its totals.
        let vp = s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Viewport(_)).then_some(*id)).unwrap();
        let (frame, _) = frame(&s.model, vp).unwrap();
        assert_eq!(frame.height as f32, TITLE_ROW + 3.0 * ROW);
        s.execute("language", &serde_json::json!({"code": "pt"})).unwrap();
        let t = table_of(&s.model, Some(id), &sc);
        assert_eq!((t.headings[1].as_str(), t.rows[0][2].as_str(), t.rows[1][0].as_str()), ("Área", "Sim", "Total"));
    }

    #[test]
    fn schedules_3d_views_and_notes_go_on_sheets() {
        let mut s = Session::new();
        s.script(
            r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
               room {"point": [4000, 3000], "name": "Living"}
               sheet {"name": "Schedules"}
               place {"sheet": "A101", "view": "Room Schedule", "at": [100, 220]}
               place {"sheet": "A101", "view": "{3D}", "at": [300, 150], "scale": 200}
               text {"view": "A101", "text": "Not for construction", "at": [30, 40]}"#,
        )
        .unwrap();
        // Walls 3 to 6, the room 7, the sheet 8; the schedule 9 and its viewport 10; the 3D view 11
        // and its viewport 12; the note 13.
        let d = draw(&s.model, 100007).unwrap();
        let png = png(&d).unwrap();
        let dark = |at: (f32, f32)| {
            let (r, g, b) = pixel(&png, at);
            r < 120 && g < 120 && b < 120
        };
        // The schedule's rules: its outline's top left corner, and the line under its headings.
        let (table, (ox, oy)) = frame(&s.model, 100009).unwrap();
        assert!(table.width > 200 && table.height > 100, "{table:?}");
        assert!(dark((ox + 0.5, oy + 0.5)), "its outline");
        assert_eq!(d.pick((ox + 4.0, oy + 4.0), 2.0), Some(100009));
        // The 3D view's picture: shaded faces, not paper, somewhere in its frame.
        let (picture, (x3, y3)) = frame(&s.model, 100011).unwrap();
        let pm = tiny_skia::Pixmap::decode_png(&png).unwrap();
        let shaded = (0..picture.width)
            .flat_map(|x| (0..picture.height).map(move |y| (x, y)))
            .filter_map(|(x, y)| pm.pixel(x3 as u32 + x, y3 as u32 + y))
            .filter(|c| (c.red(), c.green(), c.blue()) != (255, 255, 255))
            .count();
        assert!(shaded > 100, "{shaded}");
        // The note, on the paper.
        let at = d.view.px(P2(30.0, 40.0));
        assert_eq!(d.pick((at.0 + 1.0, at.1 + 6.0), 2.0), Some(100012));
    }

    #[test]
    fn a_3d_view_on_a_sheet_is_drawn_in_its_visual_style() {
        let mut s = Session::new();
        s.script(
            r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
               sheet {"name": "Views"}
               place {"sheet": "A101", "view": "{3D}", "at": [300, 150], "scale": 200}"#,
        )
        .unwrap();
        // Walls 3 to 6, the sheet 7, the 3D view 8 and its viewport 9.
        let inked = |s: &Session| {
            let d = draw(&s.model, 100006).unwrap();
            let (picture, (x, y)) = frame(&s.model, 100008).unwrap();
            let pm = tiny_skia::Pixmap::decode_png(&png(&d).unwrap()).unwrap();
            (0..picture.width)
                .flat_map(|px| (0..picture.height).map(move |py| (px, py)))
                .filter_map(|(px, py)| pm.pixel(x as u32 + px, y as u32 + py))
                .filter(|c| (c.red(), c.green(), c.blue()) != (255, 255, 255))
                .count()
        };
        let shaded = inked(&s);
        s.execute("visual_style", &serde_json::json!({"view": 100007, "style": "wireframe"})).unwrap();
        let wire = inked(&s);
        assert!(wire > 50 && wire < shaded / 4, "{wire} of {shaded}");
    }
}
