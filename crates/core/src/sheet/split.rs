//! A long schedule on sheets: its rows in blocks side by side, each under the headings again, and the rows that don't fit carried
//! on by another viewport, on this sheet or the next. Which rows a block holds is worked out as it is drawn, never stored, so rows
//! added or taken away flow on from block to block and from sheet to sheet.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::{DENSITY, Reading, Table, draw_table, placing, table_size};
use crate::ids::{Guid, Id};
use crate::model::{Element, Model, Schedule, Viewport};
use crate::render::Drawing;
use crate::schedule;

/// The most blocks a viewport stands side by side, and the most viewports one schedule runs on through.
pub const MAX_BLOCKS: u32 = 50;
pub const MAX_CHAIN: usize = 200;
/// How tall a block may be, and how far one stands from the next, mm on paper.
pub const HEIGHT_MM: std::ops::RangeInclusive<f64> = 10.0..=5000.0;
pub const GAP_MM: std::ops::RangeInclusive<f64> = 0.0..=500.0;

/// How a schedule's viewport splits its rows.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Split {
    /// How tall each block may be, its title and headings with it, mm on paper; none, as tall as `blocks` of them need.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
    /// How many blocks stand side by side at most; none, as many as its rows take.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocks: Option<u32>,
    /// Between one block and the next, mm on paper.
    #[serde(default = "gap")]
    pub gap: f64,
}

fn gap() -> f64 {
    5.0
}

/// `v` as an error says it: one too large to read by its digits, by its power of ten.
fn short(v: f64) -> String {
    if v.abs() < 1e9 { v.to_string() } else { format!("{v:e}") }
}

impl Split {
    pub fn check(&self) -> Result<(), String> {
        if self.height.is_none() && self.blocks.is_none() {
            return Err("`split` needs a `height`, a number of `blocks`, or both".into());
        }
        if let Some(h) = self.height.filter(|h| !HEIGHT_MM.contains(h)) {
            let (low, high, h) = (HEIGHT_MM.start(), HEIGHT_MM.end(), short(h));
            return Err(format!("`split`: a block's `height` is {low} to {high} mm on paper, not {h}"));
        }
        if let Some(n) = self.blocks.filter(|n| !(1..=MAX_BLOCKS).contains(n)) {
            return Err(format!("`split`: 1 to {MAX_BLOCKS} `blocks` stand side by side, not {n}"));
        }
        if !GAP_MM.contains(&self.gap) {
            return Err(format!(
                "`split`: the `gap` between blocks is {} to {} mm on paper, not {}",
                GAP_MM.start(),
                GAP_MM.end(),
                short(self.gap)
            ));
        }
        Ok(())
    }

    /// Whether it may leave rows over for a viewport that carries it on.
    pub fn leaves(&self) -> bool {
        self.height.is_some() && self.blocks.is_some()
    }
}

/// The rows of `t` from `from` on in blocks no more than `room` px tall, one row at least in each; no block ends on a group's
/// heading, which goes with the rows under it, and none starts on totals, which go with the last of the rows over them.
fn filled(t: &Table, from: usize, room: f32, most: usize) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let (mut at, last) = (from, t.row_heights.len());
    while at < last && out.len() < most {
        let (mut to, mut tall) = (at, 0.0f32);
        while let Some(h) = t.row_heights.get(to)
            && (to == at || tall + h <= room + 0.01)
        {
            tall += h;
            to += 1;
        }
        let opens = |j: usize| matches!(t.kinds.get(j), Some(Reading::Opens { .. } | Reading::Within { heading: true }));
        let sums = |j: usize| t.kinds.get(j).is_some_and(|k| k.sums());
        // The last place to end that keeps headings with what is under them, and totals with what is over them; where a group is
        // taller than the room, the headings alone; and they as they came, where they alone are.
        let ends = |keep: &dyn Fn(usize) -> bool| (at + 1..=to).rev().find(|end| *end == last || keep(*end));
        let end = ends(&|end| !opens(end - 1) && !sums(end)).or_else(|| ends(&|end| !opens(end - 1))).unwrap_or(to);
        out.push(at..end);
        at = end;
    }
    out
}

/// The rows of `t` from `from` on in the blocks `split` makes of them.
fn blocks(t: &Table, split: Option<&Split>, from: usize) -> Vec<Range<usize>> {
    let last = t.row_heights.len();
    let Some(split) = split else { return std::iter::once(from.min(last)..last).collect() };
    let most = split.blocks.unwrap_or(MAX_BLOCKS).clamp(1, MAX_BLOCKS) as usize;
    let over = t.title_row + t.head;
    let mut out = match split.height {
        Some(mm) => filled(t, from, (mm * DENSITY) as f32 - over, most),
        None => {
            // The least height that takes every row in as many blocks: blocks about as tall as each other.
            let fits = |room: f32| filled(t, from, room, most).last().is_none_or(|b| b.end >= last);
            let (mut low, mut high) = (0.0f32, t.row_heights.iter().skip(from).sum::<f32>());
            for _ in 0..24 {
                let middle = (low + high) / 2.0;
                if fits(middle) { high = middle } else { low = middle }
            }
            filled(t, from, high, most)
        }
    };
    // As many blocks as there may be, and rows left: with no number asked for, the last takes them all.
    if split.blocks.is_none()
        && let Some(end) = out.last_mut().filter(|b| b.end < last)
    {
        end.end = last;
    }
    if out.is_empty() {
        out.push(last..last);
    }
    out
}

/// A viewport's schedule as it stands there: its table, the blocks of it the viewport shows, and how far they stand apart, px.
struct Placed {
    table: Table,
    blocks: Vec<Range<usize>>,
    gap: f32,
}

/// The viewports before `vp` that its rows run on from, the first of them first; none where they come round to themselves.
fn before(m: &Model, vp: &Viewport) -> Option<Vec<Viewport>> {
    let mut out: Vec<Viewport> = Vec::new();
    let mut up = vp.continues;
    while let Some(g) = up {
        let Some(Element::Viewport(v)) = m.elements.get(g) else { break };
        if out.len() >= MAX_CHAIN {
            return None;
        }
        up = v.continues;
        out.push(v.clone());
    }
    out.reverse();
    Some(out)
}

fn placed(m: &Model, vp: &Viewport, sc: &Schedule) -> Placed {
    let mut table = placing::table(m, vp, sc);
    let from = before(m, vp).unwrap_or_default().iter().fold(0, |from, v| {
        // One with its own title, headings or width holds other rows in as much paper.
        let own = (v.table != vp.table || v.sheet != vp.sheet).then(|| placing::table(m, v, sc));
        let shown = blocks(own.as_ref().unwrap_or(&table), v.split.as_ref(), from);
        shown.last().map_or(from, |b| b.end)
    });
    if vp.continues.is_some() {
        table.title = format!("{} {}", table.title, m.language.word(bimcraft_i18n::msg!("(continued)")));
    }
    let blocks = blocks(&table, vp.split.as_ref(), from);
    Placed { table, blocks, gap: vp.split.map_or(0.0, |s| (s.gap * DENSITY) as f32) }
}

impl Table {
    /// Its rows `of` alone, under its headings, with its title or without.
    fn part(&self, of: &Range<usize>, titled: bool) -> Table {
        let rows = |j: usize| of.contains(&j);
        let keep = |v: &[f32]| v.get(of.clone()).unwrap_or_default().to_vec();
        Table {
            rows: self.rows.get(of.clone()).unwrap_or_default().to_vec(),
            row_heights: keep(&self.row_heights),
            kinds: self.kinds.get(of.clone()).unwrap_or_default().to_vec(),
            looks: self.looks.get(of.clone()).unwrap_or_default().to_vec(),
            photos: self.photos.iter().filter(|((j, _), _)| rows(*j)).map(|((j, i), p)| ((j - of.start, *i), p.clone())).collect(),
            title_visible: self.title_visible && titled,
            title_row: if titled { self.title_row } else { 0.0 },
            ..self.clone()
        }
    }
}

impl Placed {
    /// Each block's table, and where its top left corner stands, px.
    fn parts(&self) -> Vec<(Table, (f32, f32))> {
        let mut x = 0.0f32;
        let mut out = Vec::with_capacity(self.blocks.len());
        for (k, of) in self.blocks.iter().enumerate() {
            let part = self.table.part(of, k == 0);
            let wide = table_size(&part).0 as f32;
            // Every block's headings in one line, the title over the first's.
            out.push((part, (x, if k == 0 { 0.0 } else { self.table.title_row })));
            x += wide + self.gap;
        }
        out
    }
}

/// The schedule viewport `vp` shows, where it splits it or runs on from another.
fn split_of<'a>(m: &'a Model, vp: &Viewport) -> Option<&'a Schedule> {
    if vp.split.is_none() && vp.continues.is_none() {
        return None;
    }
    match m.elements.get(vp.view) {
        // With its headings down a side it stands whole ([`crate::schedule::layout`]).
        Some(Element::Schedule(sc)) if sc.layout.headings == crate::schedule::layout::Side::Top => Some(sc),
        _ => None,
    }
}

/// [`split_of`], and the schedule it shows otherwise than its own view does ([`placing::Placing`]).
fn own_of<'a>(m: &'a Model, vp: &Viewport) -> Option<&'a Schedule> {
    split_of(m, vp).or_else(|| match m.elements.get(vp.view) {
        Some(Element::Schedule(sc)) if !vp.table.is_default() && !sc.is_graphic() => Some(sc),
        _ => None,
    })
}

/// How large what viewport `vp` shows is on paper, px, where it splits its schedule or shows it its own way.
pub(super) fn size(m: &Model, vp: &Viewport) -> Option<(u32, u32)> {
    let placed = placed(m, vp, own_of(m, vp)?);
    let (mut wide, mut tall) = (1.0f32, 1.0f32);
    for (part, (x, y)) in placed.parts() {
        let (w, h) = table_size(&part);
        (wide, tall) = (wide.max(x + w as f32), tall.max(y + h as f32));
    }
    Some((wide.ceil() as u32, tall.ceil() as u32))
}

/// Draws what viewport `vp` shows of its schedule from `(x, y)` px, where it splits it or shows it its own way; whether it does.
pub(super) fn draw(d: &mut Drawing, m: &Model, vp: &Viewport, (x, y): (f32, f32)) -> bool {
    let Some(sc) = own_of(m, vp) else { return false };
    let on: Option<Id> = m.elements.id(vp.sheet);
    let placed = placed(m, vp, sc);
    if placed.idle(vp) {
        return true;
    }
    if placed.table.rows.is_empty() {
        super::note_empty(d, m, sc, on);
    }
    for (part, (px, py)) in placed.parts() {
        draw_table(d, m, &part, (x + px, y + py));
    }
    true
}

/// A schedule as its viewport stands on its sheet, for typing in its cells there: what is drawn of it, and where each row it
/// shows and each column are, from the same layout. Pixels are the sheet's, [`DENSITY`] to the mm, from the viewport's top left
/// corner.
pub struct Cells {
    /// The schedule as this sheet lists it: what the rows are of.
    pub table: Arc<schedule::Table>,
    pub drawing: Arc<Drawing>,
    /// The rows of the table this viewport shows, in order, each with its block's left edge and its own top and bottom.
    rows: Vec<(usize, [f32; 3])>,
    /// Each column's left edge from its block's, and the last one's right edge.
    edges: Vec<f32>,
    /// How tall each column's cells are lettered.
    lettering: Vec<f32>,
}

impl Cells {
    /// The rows of the table the viewport shows, in order.
    pub fn rows(&self) -> impl ExactSizeIterator<Item = usize> + '_ {
        self.rows.iter().map(|(row, _)| *row)
    }

    /// Where the cell in column `c` of the `r`th row shown stands: its left, top, right and bottom.
    pub fn cell(&self, r: usize, c: usize) -> Option<[f32; 4]> {
        let (_, [left, top, bottom]) = self.rows.get(r)?;
        Some([left + self.edges.get(c)?, *top, left + self.edges.get(c + 1)?, *bottom])
    }

    /// The cell at `(x, y)`: which of the rows shown, and its column. None over a heading, a total or between two blocks.
    pub fn at(&self, x: f32, y: f32) -> Option<(usize, usize)> {
        let r = self.rows.iter().position(|(_, [left, top, bottom])| {
            (*top..*bottom).contains(&y) && (*left..*left + self.edges.last().copied().unwrap_or(0.0)).contains(&x)
        })?;
        let (_, [left, ..]) = self.rows.get(r)?;
        Some((r, self.edges.partition_point(|e| left + e <= x).checked_sub(1)?))
    }

    /// How tall the cells of column `c` are lettered.
    pub fn lettering(&self, c: usize) -> f32 {
        self.lettering.get(c).copied().unwrap_or_default()
    }
}

/// The cells of the schedule viewport `id` shows, as they stand on its sheet; none where it shows no schedule with rows of cells.
pub fn cells(m: &Model, id: impl crate::ids::Key) -> Option<Cells> {
    let Some(Element::Viewport(vp)) = m.elements.get(id) else { return None };
    let Some(Element::Schedule(sc)) = m.elements.get(vp.view) else { return None };
    if sc.is_graphic() {
        return None;
    }
    let table = schedule::table_kept_on(m, m.elements.id(vp.view), sc, m.elements.id(vp.sheet)).ok()?;
    let view = super::framing_of(m, &super::Work::new(), vp)?;
    let mut drawing = Drawing::new(view);
    drawing.weights = m.line_weights().at(m.units.default_scale());
    let placed = placed(m, vp, sc);
    let mut edges = vec![0.0f32];
    for w in &placed.table.widths {
        edges.push(edges.last().copied().unwrap_or(0.0) + w);
    }
    let lettering = placed.table.cell_faces.iter().map(super::ZoneFace::text_height).collect();
    let mut rows = Vec::new();
    if !placed.idle(vp) {
        for (part, (x, y)) in placed.parts() {
            draw_table(&mut drawing, m, &part, (x, y));
            let mut top = y + part.title_row + part.head;
            for (height, kind) in part.row_heights.iter().zip(&part.kinds) {
                if let Reading::Cells(row) = kind {
                    rows.push((*row, [x, top, top + height]));
                }
                top += height;
            }
        }
    }
    drawing.weigh(|_| true);
    Some(Cells { table, drawing: Arc::new(drawing), rows, edges, lettering })
}

/// What a viewport leaves of its schedule for one that carries it on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Left {
    /// The elements' rows left over.
    pub rows: usize,
    /// Those, and the group headings and totals.
    pub lines: usize,
    /// The viewport that carries it on.
    pub next: Option<Id>,
    /// Whether it carries another on that leaves it nothing, so it draws nothing.
    pub idle: bool,
}

impl Placed {
    /// Whether viewport `vp`, whose this is, carries another on that leaves it nothing.
    fn idle(&self, vp: &Viewport) -> bool {
        vp.continues.is_some() && self.blocks.iter().all(Range::is_empty)
    }

    fn left(&self, vp: &Viewport, next: Option<Id>) -> Left {
        let from = self.blocks.last().map_or(0, |b| b.end);
        let over = self.table.kinds.get(from..).unwrap_or_default();
        Left { rows: over.iter().filter(|k| matches!(k, Reading::Cells(_))).count(), lines: over.len(), next, idle: self.idle(vp) }
    }
}

/// What viewport `id` leaves over, and which carries it on; none, where it splits nothing.
pub fn left(m: &Model, id: impl crate::ids::Key) -> Option<Left> {
    let Some(Element::Viewport(vp)) = m.elements.get(id) else { return None };
    Some(placed(m, vp, split_of(m, vp)?).left(vp, next(m, m.guid(id))))
}

/// How many of the rows viewport `id` shows, and of its lines, reach past its sheet's paper; none, where it splits nothing.
pub fn past_edge(m: &Model, id: impl crate::ids::Key) -> Option<(usize, usize)> {
    let Some(Element::Viewport(vp)) = m.elements.get(id) else { return None };
    let paper = m.sheet_paper(vp.sheet)?;
    let (wide, tall) = size(m, vp)?;
    let (sin, cos) = crate::render::sin_cos_degrees(vp.angle);
    let (sin, cos) = (f64::from(sin), f64::from(cos));
    // Half a millimetre over is no row lost.
    let slack = 0.5;
    let on_paper = |x: f32, y: f32| {
        let (dx, dy) = ((f64::from(x) - f64::from(wide) / 2.0) / DENSITY, (f64::from(tall) / 2.0 - f64::from(y)) / DENSITY);
        let (px, py) = (vp.at.0 + dx * cos - dy * sin, vp.at.1 + dx * sin + dy * cos);
        (-slack..=paper.0 + slack).contains(&px) && (-slack..=paper.1 + slack).contains(&py)
    };
    let (mut rows, mut lines) = (0, 0);
    for (part, (x, y)) in placed(m, vp, split_of(m, vp)?).parts() {
        let right = x + table_size(&part).0 as f32;
        let mut top = y + part.title_row + part.head;
        for (height, kind) in part.row_heights.iter().zip(&part.kinds) {
            let bottom = top + height;
            if ![(x, top), (right, top), (x, bottom), (right, bottom)].iter().all(|(x, y)| on_paper(*x, *y)) {
                lines += 1;
                rows += usize::from(matches!(kind, Reading::Cells(_)));
            }
            top = bottom;
        }
    }
    Some((rows, lines))
}

/// The viewports on `sheet` with rows, group headings or totals on no sheet, and how many: what no viewport carries on, and what
/// reaches past the paper; and those that carry on what leaves them nothing.
pub fn lost(m: &Model, sheet: impl crate::ids::Key) -> Vec<(Id, Left)> {
    let of = |id: Id| {
        let mut lost = left(m, id)?;
        if lost.next.is_some() {
            (lost.rows, lost.lines) = (0, 0);
        }
        let (rows, lines) = past_edge(m, id)?;
        (lost.rows, lost.lines) = (lost.rows + rows, lost.lines + lines);
        (lost.lines > 0 || lost.idle).then_some((id, lost))
    };
    m.on_sheet(sheet).into_iter().filter_map(of).collect()
}

/// `split` with the most blocks sheet `sheet` has room for, and where they go, for a viewport `on` that carries another on: as many
/// as its rows take where they all fit. None, where not one block finds room.
pub fn fitted(m: &Model, on: &Viewport) -> Option<(Split, crate::geom::P2)> {
    let split = on.split?;
    let holds = |blocks: Option<u32>| {
        let split = Split { blocks, ..split };
        let on = Viewport { split: Some(split), ..on.clone() };
        let (at, holds) = super::clear_spot(m, on.sheet, super::viewport_size(m, &on)?, on.angle);
        holds.then_some((split, at))
    };
    let all = Viewport { split: Some(Split { blocks: None, ..split }), ..on.clone() };
    let most = u32::try_from(placed(m, &all, split_of(m, &all)?).blocks.len()).ok()?;
    holds(None).or_else(|| (1..most).rev().find_map(|n| holds(Some(n))))
}

/// How many rows, group headings and totals each block of viewport `id` shows, and how many come before the first of them on the
/// viewports it carries on.
pub fn shown(m: &Model, id: impl crate::ids::Key) -> Option<(usize, Vec<usize>)> {
    let Some(Element::Viewport(vp)) = m.elements.get(id) else { return None };
    let blocks = placed(m, vp, split_of(m, vp)?).blocks;
    Some((blocks.first()?.start, blocks.iter().map(Range::len).collect()))
}

/// The viewport that carries on what `id` leaves.
pub fn next(m: &Model, id: Guid) -> Option<Id> {
    let on = |at: &Id| matches!(m.elements.get(at), Some(Element::Viewport(v)) if v.continues == Some(id));
    let found = m.lookup().referrers(&id).find(on);
    // Its twin, which tests hold it to: the one found looking at every element.
    #[cfg(test)]
    assert_eq!(found, m.elements.iter().map(|(at, _)| *at).find(on), "what points at a viewport isn't all that does");
    found
}

/// The viewports among `ids` that carry on one of `gone`, each carrying on the nearest before it that stays, or none.
pub(crate) fn relinked(m: &Model, ids: impl Iterator<Item = Id>, gone: &BTreeSet<Guid>) -> BTreeMap<Id, Viewport> {
    let mut out = BTreeMap::new();
    for id in ids {
        let Some(Element::Viewport(v)) = m.elements.get(id) else { continue };
        if gone.contains(&m.guid(id)) || v.continues.is_none_or(|up| !gone.contains(&up)) {
            continue;
        }
        let mut v = v.clone();
        for _ in 0..=MAX_CHAIN {
            let Some(up) = v.continues.filter(|up| gone.contains(up)) else { break };
            v.continues = match m.elements.get(up) {
                Some(Element::Viewport(up)) => up.continues,
                _ => None,
            };
        }
        out.insert(id, v);
    }
    out
}

/// Whether viewport `vp`'s split and what it runs on from are sound.
pub(crate) fn check(m: &Model, id: Guid, vp: &Viewport) -> Result<(), String> {
    if !vp.table.is_default() {
        vp.table.check()?;
        if !matches!(m.elements.get(vp.view), Some(Element::Schedule(sc)) if !sc.is_graphic()) {
            return Err("`table`, its title, headings and width there, is for a placed schedule of rows".into());
        }
    }
    if vp.split.is_none() && vp.continues.is_none() {
        return Ok(());
    }
    let Some(Element::Schedule(sc)) = m.elements.get(vp.view) else {
        return Err("only a schedule is split, or carried on from another sheet".into());
    };
    if sc.graphic.is_some() {
        return Err(format!("{} shows drawings, not rows, so it isn't split", sc.name));
    }
    if sc.layout.headings != crate::schedule::layout::Side::Top {
        return Err(format!(
            "{} has its headings at its side, so it isn't split; give its `layout` headings at the top, or take the viewport's `split` away",
            sc.name
        ));
    }
    if let Some(s) = &vp.split {
        s.check()?;
    }
    let Some(up) = vp.continues else { return Ok(()) };
    if up == id {
        return Err("`continues`: a viewport can't carry itself on".into());
    }
    let Some(Element::Viewport(from)) = m.elements.get(up) else {
        return Err("`continues` is the viewport whose rows it carries on".into());
    };
    if from.view != vp.view {
        return Err("`continues`: it carries on the same schedule".into());
    }
    if !from.split.is_some_and(|s| s.leaves()) {
        return Err(
            "`continues`: the viewport it carries on leaves no rows over; give that one's `split` a `height` and a number of `blocks`, or \
             delete this one first"
                .into(),
        );
    }
    if sc.visible_in.as_ref().is_some_and(crate::schedule::VisibleIn::is_sheet) {
        return Err(format!("{} lists what each sheet's own plans show, so no other sheet carries it on", sc.name));
    }
    let twice = |at: Id| m.guid(at) != id && matches!(m.elements.get(at), Some(Element::Viewport(v)) if v.continues == Some(up));
    if m.lookup().referrers(&up).any(twice) {
        return Err("`continues`: another viewport carries that one on already".into());
    }
    // Round to itself, or past the most there may be.
    let (mut seen, mut at) = (0, Some(up));
    while let Some(g) = at {
        seen += 1;
        if g == id || seen > MAX_CHAIN {
            return Err(format!("`continues`: a schedule runs on through up to {MAX_CHAIN} viewports, and never round to one of them"));
        }
        at = match m.elements.get(g) {
            Some(Element::Viewport(v)) => v.continues,
            _ => None,
        };
    }
    Ok(())
}

/// Notes in `sheet`'s drawing what of its schedules is on no sheet.
pub(super) fn note_lost(d: &mut Drawing, m: &Model, sheet: impl crate::ids::Key) {
    for (id, left) in lost(m, sheet) {
        let Some(Element::Viewport(vp)) = m.elements.get(id) else { continue };
        let Some(Element::Schedule(sc)) = m.elements.get(vp.view) else { continue };
        if d.notes.len() >= 32 {
            continue;
        }
        if left.idle {
            d.notes.push(format!(
                "viewport {id} carries `{}` on, and nothing is left for it: it draws nothing; `delete` it, or leave it for rows to come",
                sc.name
            ));
        } else {
            d.notes.push(format!(
                "`{}` is not all on sheets: {} rows and {} group headings and totals of viewport {id} are left \
                 over or past the paper's edge; `place` what is left over with `continues`: {id}",
                sc.name,
                left.rows,
                left.lines - left.rows
            ));
        }
    }
}
