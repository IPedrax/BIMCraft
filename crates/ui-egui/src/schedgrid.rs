//! The schedule on screen, as a grid: only the rows and columns in sight are laid out, however many the schedule has. Its
//! headings and first columns stay while the rest scrolls; a column is resized, moved, sorted, totalled, hidden and renamed at its
//! heading; cells are picked in ranges, with the mouse or the arrows, and what they add up to is said below. What it changes
//! of the schedule goes through the `schedule` command ([`BimApp::change_schedule`]); how each view of one is scrolled, zoomed
//! and picked is the window's ([`View`]), never the project's.

pub(crate) mod checks;
mod edit;
pub(crate) mod exchange;
mod groups;
pub(crate) mod photos;
mod placed;
pub(crate) mod ribbon;
mod rooms;

use std::collections::HashSet;
use std::sync::Arc;

use bimcraft_core::model::{Id, Model, Schedule};
use bimcraft_core::schedule::{self, Alignment, Column, Field, Filter, Kind, Op, Sort, Table};
use bimcraft_i18n::msg;
use egui::containers::scroll_area::{DragScroll, ScrollSource};
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    Align2, Color32, CursorIcon, EventFilter, FontId, Frame, Galley, Id as UiId, Key, Modifiers, Pos2, Rect, Response, RichText, Role,
    ScrollArea, Sense, Stroke, TextEdit, Ui, WidgetInfo, pos2, vec2,
};
use serde_json::{Value, json};

use crate::context;
use crate::lang::{t, tf};
use crate::style::pal;
use crate::{BimApp, canvas, schedstyle};

/// A row's and the headings' height, a cell's margin at each side, and the row numbers' width, at zoom 1.
const ROW: f32 = 23.0;
const HEAD: f32 = 27.0;
const PAD: f32 = 7.0;
const GUTTER: f32 = 44.0;
/// How wide a column of its own width on paper shows, a millimetre: the interface's lettering is larger than the sheet's.
const PER_MM: f32 = 5.0;
/// The narrowest and widest a column fitted to its cells is.
const FIT: std::ops::RangeInclusive<f32> = 44.0..=460.0;
const ZOOM: std::ops::RangeInclusive<f32> = 0.5..=3.0;
/// How many rows, spread over the table, a column is fitted to.
const FITTED: usize = 2000;
/// The most cells a range is added up over.
const ADDED: usize = 2_000_000;

/// How one schedule is looked at in the window.
#[derive(Clone)]
pub(crate) struct View {
    pub(crate) zoom: f32,
    /// How many columns stay at the left while the rest scrolls.
    pub(crate) frozen: usize,
    /// Whether the columns it hides show, dimmed.
    pub(crate) hidden: bool,
    /// Whether it shows its sheet's fills, colours and letter case.
    pub(crate) dressed: bool,
    /// Whether it shows only the rows of what's selected.
    pub(crate) selected_only: bool,
    /// The cell the keys start from, and the range's far corner: a row and a column as shown.
    pub(crate) at: Option<(usize, usize)>,
    pub(crate) to: (usize, usize),
    /// Bring the cell at `to` into sight on the next frame.
    reveal: bool,
    /// What was selected when it was last drawn: a selection made elsewhere brings its row into sight.
    seen: Vec<Id>,
    pub(crate) find: String,
    /// The columns' widths fitted to their cells at zoom 1, and the table they are of.
    fitted: Option<(Arc<Table>, bool, Vec<f32>)>,
    /// A column being made wider: which, and how wide it is now.
    wide: Option<(usize, f32)>,
    /// The heading being written: which column's, and what is typed.
    rename: Option<(usize, String)>,
    /// The heading over several columns being written: the first of them, the one after the last, and what is typed.
    above: Option<(usize, usize, String)>,
    /// The cell being written.
    edit: Option<edit::Edit>,
    /// Where the keys go once what was typed is written: an element's row, wherever that sorts it to, and a column.
    follow: Option<(Id, usize)>,
    /// What was typed in the same frame after the Enter or Tab that wrote a cell, those keys in it: the next cells'.
    late: String,
    /// Give the grid the keyboard back on the next frame.
    back: bool,
    pub(crate) replace: String,
    /// The cell a right click was on.
    menu_at: Option<(usize, usize)>,
    /// The cells that fail its checks and those that changed, of the table they were found in.
    marks: Option<Arc<checks::Marks>>,
    /// The grid's own place among what may have the keyboard.
    keys: Option<UiId>,
    /// How far it is scrolled on the next frame, so that what was under the pointer stays there as it zooms.
    scroll: Option<egui::Vec2>,
}

impl Default for View {
    fn default() -> View {
        View {
            zoom: 1.0,
            frozen: 1,
            hidden: false,
            dressed: false,
            selected_only: false,
            at: None,
            to: (0, 0),
            reveal: false,
            seen: Vec::new(),
            find: String::new(),
            fitted: None,
            wide: None,
            rename: None,
            above: None,
            edit: None,
            follow: None,
            late: String::new(),
            back: false,
            replace: String::new(),
            menu_at: None,
            marks: None,
            keys: None,
            scroll: None,
        }
    }
}

impl View {
    /// Whether a cell is being typed in.
    #[cfg(test)]
    pub(crate) fn typing(&self) -> bool {
        self.edit.is_some()
    }

    /// The range picked: its first and last row, and its first and last column.
    pub(crate) fn range(&self) -> Option<[(usize, usize); 2]> {
        let (r, c) = self.at?;
        let (r1, c1) = self.to;
        Some([(r.min(r1), r.max(r1)), (c.min(c1), c.max(c1))])
    }

    /// Goes on to the row of [`View::follow`], in the table as it was sorted again.
    fn catch_up(&mut self, shown: &Shown) {
        if let Some((id, c)) = self.follow.take()
            && let Some(r) = (0..shown.rows.len()).find(|r| shown.ids(*r).contains(&id))
        {
            self.go((r, c), false);
        }
    }

    fn go(&mut self, to: (usize, usize), further: bool) {
        self.to = to;
        if !further || self.at.is_none() {
            self.at = Some(to);
        }
        self.reveal = true;
    }
}

/// What the grid asks for once it is drawn.
#[derive(Default)]
struct Asked {
    /// The `schedule` command's parameters, without its name.
    change: Option<Value>,
    /// Elements to pick, as a click with these keys does.
    pick: Option<(Vec<Id>, Modifiers)>,
    /// Schedule Properties at this tab, with this field picked.
    dialog: Option<(usize, Option<usize>)>,
    /// What of that tab is open.
    opens: Opens,
    action: Option<context::Action>,
    /// Cells to write.
    set: Vec<edit::Set>,
    /// Photos to load from files, the first into this cell and the rest down its column.
    photos: Option<(usize, usize)>,
    /// A column of photos to add, as this field.
    photo_column: Option<usize>,
    /// What to say in the status bar.
    said: Option<String>,
    /// Turn what is found into what is typed beside it, throughout.
    replace: bool,
    /// What else is done, once the schedule is drawn.
    then: Option<Then>,
}

type Then = Box<dyn FnOnce(&mut BimApp)>;

/// What Schedule Properties opens with, on the tab asked for.
#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) enum Opens {
    #[default]
    Tab,
    /// A calculated value to write.
    Calculated,
    /// The picked field's format.
    Format,
    /// The picked field's conditional formats.
    Conditional,
}

/// The table of schedule `sc`, with the columns it hides or without.
fn look(m: &Model, id: Option<Id>, sc: &Schedule, hidden: bool) -> Result<Arc<Table>, String> {
    if hidden { schedule::table_with_hidden(m, id, sc) } else { schedule::table_kept(m, id, sc) }
}

/// How a cell's value reads: in the project's units, or the field's own, with its prefix and suffix.
struct Reads<'a> {
    m: &'a Model,
    sc: &'a Schedule,
    /// How many elements it lists.
    count: usize,
    show_units: bool,
    /// In the letter case its sheet writes it in.
    cased: bool,
}

impl Reads<'_> {
    fn value(&self, c: &Column, format: Option<&schedule::FieldFormat>, v: &Value) -> String {
        // As on the sheet: a cell whose value is zero is left empty when the schedule says so.
        if self.sc.suppress_zero && v.as_f64() == Some(0.0) {
            return String::new();
        }
        let m = self.m;
        let show = schedule::Show {
            units: m.units,
            display: &m.display,
            decimals: m.decimals,
            show_units: self.show_units,
            signs: m.signs.clone(),
            rounding: m.rounding,
        };
        let text = schedule::shown_formatted(show, c.kind, format, v);
        if v.is_boolean() { t(&text).to_string() } else { text }
    }

    fn cell(&self, c: &Column, v: &Value) -> String {
        if let Some(text) = schedule::stand_in(c, v) {
            return text.to_string();
        }
        let text = schedule::affixed(c.prefix.as_deref(), c.suffix.as_deref(), self.value(c, c.format.as_ref(), v));
        if self.cased { schedule::in_case(&text, c.cell_case) } else { text }
    }

    fn total(&self, i: usize, c: &Column, v: &Value) -> String {
        if v.is_null() && i == 0 {
            return schedule::total_label(self.sc, self.count, &|w| t(w).to_string());
        }
        self.total_of(c, v)
    }

    fn total_of(&self, c: &Column, v: &Value) -> String {
        if let Some(text) = schedule::stand_in(c, v).filter(|_| v.is_number()) {
            return text.to_string();
        }
        let text = self.value(c, c.total_format.as_ref().or(c.format.as_ref()), v);
        // A label isn't a sum: it takes no prefix, as on the sheet.
        let text = if v.is_string() { text } else { schedule::affixed(c.total_prefix.as_deref(), c.total_suffix.as_deref(), text) };
        if self.cased { schedule::in_case(&text, c.total_case) } else { text }
    }

    fn heading(&self, c: &Column) -> String {
        let named = Column { heading: crate::schedfields::named(&c.heading), ..c.clone() };
        let show = schedule::unit_show(&self.m.display, self.show_units, c.kind, c.format.as_ref());
        let case = if self.cased { c.heading_case } else { schedule::TextCase::AsTyped };
        schedule::heading_shown(self.m.units, &self.m.display, show, case, &named)
    }
}

/// Where the grid's rows and columns stand on screen.
struct Lay {
    /// What of the window it has.
    clip: Rect,
    /// Where its content's corner is, scrolled.
    origin: Pos2,
    /// Each column's left edge from the row numbers' right one, and the last one's right edge.
    edges: Vec<f32>,
    frozen: usize,
    rows: usize,
    row: f32,
    /// The totals' height, under the last row: a line of text's, however tall its photos make the rows.
    foot: f32,
    /// The headings' height, and how much of it, at the top, the headings columns share have; which columns stand under one.
    head: f32,
    over: f32,
    under: Vec<bool>,
    gutter: f32,
    /// Which row each of the groups' headings and totals stands over, in order: a line of text's height each.
    bands: Vec<usize>,
}

impl Lay {
    fn columns(&self) -> usize {
        self.edges.len().saturating_sub(1)
    }

    fn width(&self) -> f32 {
        self.edges.last().copied().unwrap_or(0.0)
    }

    /// Where the columns that scroll come out from: right of those that stay.
    fn held(&self) -> f32 {
        self.clip.left() + self.gutter + self.edges.get(self.frozen).copied().unwrap_or(0.0)
    }

    /// Column `c` across the window, before what covers it.
    fn across(&self, c: usize) -> (f32, f32) {
        let from = if c < self.frozen { self.clip.left() } else { self.origin.x } + self.gutter;
        let edge = |i: usize| from + self.edges.get(i).copied().unwrap_or(0.0);
        (edge(c), edge(c + 1))
    }

    fn down(&self, r: usize) -> (f32, f32) {
        let bands = self.bands.partition_point(|before| *before <= r);
        let top = self.origin.y + self.head + r as f32 * self.row + bands as f32 * self.foot;
        (top, top + if r < self.rows { self.row } else { self.foot })
    }

    /// The groups' headings and totals in sight, each with its top.
    fn bands_in_sight(&self) -> impl Iterator<Item = (usize, f32)> {
        let rows = self.in_sight();
        let from = self.bands.partition_point(|before| *before < rows.start);
        let to = self.bands.partition_point(|before| *before <= rows.end);
        (from..to).filter_map(|i| {
            let before = *self.bands.get(i)? as f32;
            Some((i, self.origin.y + self.head + before * self.row + i as f32 * self.foot))
        })
    }

    /// The first row that starts below `y`.
    fn row_after(&self, y: f32) -> usize {
        let (mut low, mut high) = (0, self.rows);
        while low < high {
            let middle = (low + high) / 2;
            if self.down(middle).0 <= y { low = middle + 1 } else { high = middle }
        }
        low
    }

    fn cell(&self, r: usize, c: usize) -> Rect {
        let ((x0, x1), (y0, y1)) = (self.across(c), self.down(r));
        Rect::from_min_max(pos2(x0, y0), pos2(x1, y1))
    }

    fn heading(&self, c: usize) -> Rect {
        let (x0, x1) = self.across(c);
        let over = if self.under.get(c) == Some(&true) { self.over } else { 0.0 };
        Rect::from_min_max(pos2(x0, self.clip.top() + over), pos2(x1, self.clip.top() + self.head))
    }

    /// What of the window column `c` may draw in: right of the columns that stay, unless it is one.
    fn seen(&self, c: usize, below: bool) -> Rect {
        let left = if c < self.frozen { self.clip.left() + self.gutter } else { self.held() };
        let top = self.clip.top() + if below { self.head } else { 0.0 };
        Rect::from_min_max(pos2(left, top), self.clip.max)
    }

    /// The rows in sight.
    fn in_sight(&self) -> std::ops::Range<usize> {
        self.row_after(self.clip.top() + self.head).saturating_sub(1)..self.row_after(self.clip.bottom())
    }

    /// The columns in sight.
    fn shown(&self) -> Vec<usize> {
        let sight = self.clip.x_range();
        (0..self.columns())
            .filter(|c| {
                let (x0, x1) = self.across(*c);
                *c < self.frozen || (x1 > self.held() && x0 < sight.max)
            })
            .collect()
    }

    fn row_at(&self, y: f32) -> usize {
        self.row_after(y).saturating_sub(1)
    }

    /// The cell under `p`: none over the totals under the last row or a group's heading or totals, which are no row.
    fn cell_at(&self, p: Pos2) -> Option<(usize, usize)> {
        let r = self.row_at(p.y);
        (self.rows > 0 && (self.down(r).0..self.down(r).1).contains(&p.y)).then(|| (r, self.column_at(p.x)))
    }

    fn column_at(&self, x: f32) -> usize {
        let frozen = x < self.held();
        let from = if frozen { self.clip.left() } else { self.origin.x } + self.gutter;
        let c = self.edges.partition_point(|e| from + e <= x).saturating_sub(1);
        c.min(self.columns().saturating_sub(1))
    }

    /// The gap between columns nearest `x`: what a column moved is let go in.
    fn gap_at(&self, x: f32) -> usize {
        let c = self.column_at(x);
        let (x0, x1) = self.across(c);
        if x > (x0 + x1) / 2.0 { c + 1 } else { c }
    }
}

/// Where a schedule's cells stand on screen, for what picks and types in them: the grid's ([`Lay`]), or a sheet's
/// ([`placed::Paper`]).
trait Cells {
    fn rows(&self) -> usize;
    fn columns(&self) -> usize;
    fn cell(&self, r: usize, c: usize) -> Rect;
    /// What of the window the cells of column `c` may draw in.
    fn sight(&self, c: usize) -> Rect;
    /// The cell under `p`: none over a total, a group's heading or empty ground.
    fn at(&self, p: Pos2) -> Option<(usize, usize)>;
    /// The cell a range dragged to `p` ends in, `was` where it says nothing new.
    fn nearest(&self, p: Pos2, was: (usize, usize)) -> (usize, usize);
    /// Whether `p` is over the numbers of the rows, which pick them whole.
    fn numbers(&self, p: Pos2) -> bool;
    /// Whether a range dragged to `p` scrolls on.
    fn scrolls(&self, p: Pos2) -> bool;
    /// How many rows Page Up and Page Down go.
    fn page(&self) -> usize;
    /// How large what is typed in column `c` is lettered; none, as the window's own fields are.
    fn lettering(&self, c: usize) -> Option<f32>;
}

impl Cells for Lay {
    fn rows(&self) -> usize {
        self.rows
    }

    fn columns(&self) -> usize {
        Lay::columns(self)
    }

    fn cell(&self, r: usize, c: usize) -> Rect {
        Lay::cell(self, r, c)
    }

    fn sight(&self, c: usize) -> Rect {
        self.seen(c, true)
    }

    fn at(&self, p: Pos2) -> Option<(usize, usize)> {
        self.cell_at(p)
    }

    fn nearest(&self, p: Pos2, _: (usize, usize)) -> (usize, usize) {
        (self.row_at(p.y), self.column_at(p.x))
    }

    fn numbers(&self, p: Pos2) -> bool {
        p.x < self.clip.left() + self.gutter
    }

    fn scrolls(&self, p: Pos2) -> bool {
        !self.clip.shrink(self.row).contains(p)
    }

    fn page(&self) -> usize {
        ((self.clip.height() / self.row) as usize).saturating_sub(2).max(1)
    }

    fn lettering(&self, _: usize) -> Option<f32> {
        None
    }
}

/// `text` on one line of `width`, cut with an ellipsis where it is longer.
fn line(ui: &Ui, text: &str, size: f32, color: Color32, width: f32) -> Arc<Galley> {
    let mut job = LayoutJob::single_section(text.to_string(), TextFormat::simple(FontId::proportional(size), color));
    job.wrap = TextWrapping::truncate_at_width(width.max(1.0));
    ui.painter().layout_job(job)
}

/// Draws `text` in `rect` by `alignment`, only within `sight`; bold, struck twice. Whether all of it fitted.
#[allow(clippy::too_many_arguments)]
fn write(ui: &Ui, rect: Rect, sight: Rect, text: &str, size: f32, color: Color32, alignment: Alignment, bold: bool) -> bool {
    if text.is_empty() {
        return true;
    }
    let pad = PAD * size / 13.0;
    let galley = line(ui, text, size, color, rect.width() - 2.0 * pad);
    let x = match alignment {
        Alignment::Left => rect.left() + pad,
        Alignment::Center => rect.center().x - galley.size().x / 2.0,
        Alignment::Right => rect.right() - pad - galley.size().x,
    };
    // On whole pixels, and bold by whole pixels more, so it is as bold at every zoom.
    let dots = ui.ctx().pixels_per_point();
    let at = pos2((x * dots).round() / dots, rect.center().y - galley.size().y / 2.0);
    let whole = !galley.elided;
    let painter = ui.painter().with_clip_rect(sight.intersect(rect).intersect(ui.clip_rect()));
    if bold {
        painter.galley(at + vec2((size * dots / 20.0).round().max(1.0) / dots, 0.0), Arc::clone(&galley), color);
    }
    painter.galley(at, galley, color);
    whole
}

fn ink(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// Black or white, whichever reads on a cell filled with `c`.
fn legible(c: [u8; 3]) -> Color32 {
    let [r, g, b] = c.map(f32::from);
    if 0.299 * r + 0.587 * g + 0.114 * b > 140.0 { Color32::BLACK } else { Color32::WHITE }
}

/// Each column's width at zoom 1: its own on paper, or fitted to its heading and the longest of its cells.
fn widths(ui: &Ui, view: &mut View, table: &Arc<Table>, reads: &Reads) -> Vec<f32> {
    let fresh = view.fitted.as_ref().is_some_and(|(of, units, _)| Arc::ptr_eq(of, table) && *units == reads.show_units);
    if !fresh {
        let step = table.rows.len().div_ceil(FITTED).max(1);
        let measure = |text: &str| ui.painter().layout_no_wrap(text.to_string(), FontId::proportional(13.0), Color32::WHITE).size().x;
        let fit = |(i, c): (usize, &Column)| {
            if c.kind == Kind::Image {
                return (measure(&reads.heading(c)) + 18.0 + 2.0 * PAD).clamp(photos::WIDTH, *FIT.end());
            }
            let feet = table.bands.iter().filter_map(|b| b.cells.get(i)).filter(|v| !v.is_null()).take(FITTED);
            let cells = table.rows.iter().step_by(step).filter_map(|row| Some(reads.cell(c, row.get(i)?)));
            let cells = cells.chain(feet.map(|v| reads.total_of(c, v)));
            let total = table.totals.iter().filter_map(|r| r.get(i)).map(|v| reads.total(i, c, v));
            let longest = cells.chain(total).max_by_key(|s| s.chars().count()).unwrap_or_default();
            // Its heading leaves room for the button beside it.
            let wide = measure(&longest).max(measure(&reads.heading(c)) + 16.0) + 2.0 * PAD + 2.0;
            wide.clamp(*FIT.start(), *FIT.end())
        };
        view.fitted = Some((Arc::clone(table), reads.show_units, table.columns.iter().enumerate().map(fit).collect()));
    }
    let fitted = view.fitted.as_ref().map(|(_, _, w)| w.as_slice()).unwrap_or_default();
    let own = |c: &Column| c.width_mm.map(|mm| (mm as f32 * PER_MM).max(12.0));
    let mut out: Vec<f32> =
        table.columns.iter().enumerate().map(|(i, c)| own(c).unwrap_or(fitted.get(i).copied().unwrap_or(80.0))).collect();
    if let Some((i, w)) = view.wide
        && let Some(x) = out.get_mut(i)
    {
        *x = w;
    }
    out
}

/// What the cells of a range come to: how many are filled, and the sum of its numbers where it has any.
struct Added {
    filled: usize,
    numbers: usize,
    sum: f64,
    /// What they all hold, where they hold the same.
    column: Option<usize>,
}

fn added(table: &Table, rows: &[usize], [(r0, r1), (c0, c1)]: [(usize, usize); 2]) -> Option<Added> {
    let cells = (r1 - r0 + 1).checked_mul(c1 - c0 + 1)?;
    if !(2..=ADDED).contains(&cells) {
        return None;
    }
    let mut out = Added { filled: 0, numbers: 0, sum: 0.0, column: None };
    let mut kinds: Vec<Kind> = Vec::new();
    for c in c0..=c1 {
        let kind = table.columns.get(c)?.kind;
        for r in rows.get(r0..=r1)? {
            let v = table.rows.get(*r)?.get(c)?;
            out.filled += usize::from(!v.is_null() && v.as_str() != Some(""));
            if let Some(x) = v.as_f64() {
                out.numbers += 1;
                out.sum += x;
                if !kinds.contains(&kind) {
                    kinds.push(kind);
                    out.column = Some(c);
                }
            }
        }
    }
    if kinds.len() > 1 {
        out.column = None;
    }
    Some(out)
}

/// What the menu calls the columns of a Revision Register headed by `by`.
fn headed(by: schedule::register::Register) -> &'static str {
    match by {
        schedule::register::Register::Description => msg!("Head Columns by Description"),
        schedule::register::Register::Date => msg!("Head Columns by Date"),
    }
}

/// The filter that keeps the rows holding what `v` is, or that leaves them out.
fn filter_by(field: &str, v: &Value, keep: bool) -> Filter {
    let empty = v.is_null() || v.as_str() == Some("");
    let (op, value) = match (empty, keep) {
        (true, true) => (Op::HasNoValue, Value::Null),
        (true, false) => (Op::HasValue, Value::Null),
        (false, true) => (Op::Equals, v.clone()),
        (false, false) => (Op::NotEquals, v.clone()),
    };
    Filter { field: field.to_string(), op, value, ..Default::default() }
}

/// The schedule as the grid draws it.
struct Shown<'a> {
    m: &'a Model,
    sc: &'a Schedule,
    table: &'a Arc<Table>,
    /// Its fields, hidden ones too, and which of them each column is.
    fields: &'a [Field],
    of: &'a [usize],
    /// The rows of the table it shows, in order.
    rows: &'a [usize],
    selected: &'a HashSet<Id>,
    /// Whether its columns are its own to change: a material takeoff's are not.
    open: bool,
    marks: &'a checks::Marks,
}

impl Shown<'_> {
    fn field(&self, column: usize) -> Option<(usize, &Field)> {
        let i = *self.of.get(column)?;
        Some((i, self.fields.get(i)?))
    }

    fn ids(&self, row: usize) -> &[Id] {
        self.rows.get(row).and_then(|r| self.table.ids.get(*r)).map_or(&[], Vec::as_slice)
    }

    fn value(&self, row: usize, column: usize) -> Option<&Value> {
        self.table.rows.get(*self.rows.get(row)?)?.get(column)
    }

    /// Its fields with that of `column` changed.
    fn with(&self, column: usize, change: impl FnOnce(&mut Field)) -> Option<Value> {
        let (i, _) = self.field(column)?;
        let mut fields = self.fields.to_vec();
        change(fields.get_mut(i)?);
        Some(json!({"fields": fields}))
    }

    /// Its fields with that of `column` before that of the column at `gap`, or last.
    fn moved(&self, column: usize, gap: usize) -> Option<Value> {
        let from = *self.of.get(column)?;
        let to = self.of.get(gap).copied().unwrap_or(self.fields.len());
        // A register's columns are one field's, which moves whole.
        if to == from || to == from + 1 {
            return None;
        }
        let mut fields = self.fields.to_vec();
        let field = fields.remove(from);
        fields.insert(if to > from { to - 1 } else { to }, field);
        Some(json!({"fields": fields}))
    }

    /// Which way the rows are sorted by column `c`, first or within their groups: descending or not.
    fn sorts(&self, c: usize) -> Option<bool> {
        let (_, f) = self.field(c)?;
        let first = self.sc.sort.iter().find(|s| s.field == f.name || !(s.header || s.footer))?;
        (first.field == f.name).then_some(first.descending)
    }

    /// Sorted first by column `c`, or first within the groups its rows stand in; the ones it sorted by before come after it.
    fn sorted(&self, c: usize, descending: bool) -> Option<Value> {
        let (_, f) = self.field(c)?;
        let (mut sort, rest): (Vec<Sort>, Vec<Sort>) = self.sc.sort.iter().cloned().partition(|s| s.header || s.footer);
        match sort.iter_mut().find(|s| s.field == f.name) {
            Some(group) => group.descending = descending,
            None => sort.push(Sort { field: f.name.clone(), descending, ..Sort::default() }),
        }
        sort.extend(rest.into_iter().filter(|s| s.field != f.name));
        sort.truncate(schedule::MAX_FIELDS);
        Some(json!({"sort": sort}))
    }

    /// Filtered to the rows that say what the cell at `r`, `c` does, or to the rest.
    fn filtered(&self, r: usize, c: usize, keep: bool) -> Option<Value> {
        let ((_, f), v) = (self.field(c)?, self.value(r, c)?);
        let filters = self.sc.matching.narrowed(&self.sc.filters, &filter_by(&f.name, v, keep));
        Some(json!({"filters": filters}))
    }

    /// Whether column `c` is one revision's, of a Revision Register: headed by it, and not filtered by.
    fn registers(&self, c: usize) -> bool {
        self.field(c).is_some_and(|(_, f)| schedule::register::is(&self.sc.category(), f))
    }

    /// Column `c`'s heading written where it stands.
    fn rename(&self, c: usize, view: &mut View) {
        view.rename = self.field(c).map(|(_, f)| (c, f.heading.clone().unwrap_or_else(|| t(&f.name).to_string())));
    }

    /// The fields it doesn't show yet: one picked goes in as its field `at`.
    fn insert_list(&self, ui: &mut Ui, at: usize, asked: &mut Asked) {
        ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            let there: HashSet<&str> = self.fields.iter().map(|f| f.name.as_str()).collect();
            for (name, _) in schedule::fields(self.m, &self.sc.category()) {
                if there.contains(name.as_str()) {
                    continue;
                }
                if ui.button(t(&name)).clicked() {
                    let mut fields = self.fields.to_vec();
                    fields.insert(at.min(fields.len()), Field { name: name.clone(), ..Field::default() });
                    asked.change = Some(json!({"fields": fields}));
                    ui.close();
                }
            }
        });
    }

    /// What a right click on column `c`'s heading, or its button, offers.
    fn heading_menu(&self, ui: &mut Ui, c: usize, view: &mut View, asked: &mut Asked) {
        let Some((i, f)) = self.field(c) else { return };
        let sorted = self.sorts(c);
        let item = |ui: &mut Ui, on: bool, enabled: bool, label: &str| {
            let hit = ui.add_enabled(enabled, egui::Button::new(t(label)).selected(on)).clicked();
            if hit {
                ui.close();
            }
            hit
        };
        if item(ui, sorted == Some(false), self.open, msg!("Sort Ascending")) {
            asked.change = self.sorted(c, false);
        }
        if item(ui, sorted == Some(true), self.open, msg!("Sort Descending")) {
            asked.change = self.sorted(c, true);
        }
        let filtered = self.sc.filters.iter().any(|x| x.field == f.name);
        if item(ui, false, self.open && filtered, msg!("Clear This Field's Filters")) {
            let mut left: Vec<Filter> = self.sc.filters.iter().filter(|x| x.field != f.name).cloned().collect();
            schedule::matching::tidy(&mut left);
            asked.change = Some(json!({"filters": left}));
        }
        ui.separator();
        // A register's columns are headed by their revisions; Heading Above is over them all.
        let register = self.registers(c);
        if item(ui, false, self.open && !register, msg!("Rename Heading")) {
            self.rename(c, view);
        }
        if item(ui, false, self.open, msg!("Heading Above…")) {
            view.above = Some(groups::over(self, view, c));
        }
        let numbers = self.table.columns.get(c).is_some_and(|c| !(c.kind.worded() || c.kind == Kind::YesNo));
        if item(ui, f.total, self.open && numbers, msg!("Calculate Total")) {
            asked.change = self.with(c, |f| {
                f.total = !f.total;
                f.middle = f.middle && !f.total;
            });
        }
        if register {
            let now = f.register.unwrap_or_default();
            for by in schedule::register::Register::ALL {
                if item(ui, now == by, self.open, headed(by)) && now != by {
                    asked.change = self.with(c, |f| f.register = Some(by));
                }
            }
        }
        if item(ui, false, self.open, msg!("Format…")) {
            asked.dialog = Some((3, Some(i)));
        }
        ui.separator();
        ui.add_enabled_ui(self.open, |ui| {
            ui.menu_button(t(msg!("Insert Field")), |ui| {
                self.insert_list(ui, i + 1, asked);
            });
        });
        let photos = self.open && bimcraft_core::photos::column(self.m, self.sc, i + 1).is_some();
        if item(ui, false, photos, msg!("Insert Photo Column")) {
            asked.photo_column = Some(i + 1);
        }
        let last = self.fields.iter().filter(|f| !f.hidden).count() < 2;
        if f.hidden {
            if item(ui, false, self.open, msg!("Unhide Column")) {
                asked.change = self.with(c, |f| f.hidden = false);
            }
        } else if item(ui, false, self.open && !last, msg!("Hide Column")) {
            asked.change = self.with(c, |f| f.hidden = true);
        }
        if item(ui, false, self.open && f.width_mm.is_some(), msg!("Fit Column to Its Cells")) {
            asked.change = self.with(c, |f| f.width_mm = None);
        }
        ui.separator();
        if item(ui, false, true, msg!("Freeze up to This Column")) {
            view.frozen = c + 1;
        }
        if item(ui, false, view.frozen > 0, msg!("Unfreeze Columns")) {
            view.frozen = 0;
        }
    }

    /// Row `r` and the column of `field`, as a style is given to them.
    fn place<'s>(&self, r: usize, field: &'s str) -> schedstyle::Place<'s>
    where
        Self: 's,
    {
        let group = self.rows.get(r).and_then(|r| self.table.groups.get(*r)).cloned().unwrap_or_default();
        // A grouped row is its group's; another, its element's.
        let element = self.ids(r).first().filter(|id| group.is_empty() && self.m.elements.contains_key(**id)).map(|id| self.m.guid(*id));
        schedstyle::Place { element, group, field }
    }

    /// What a right click on a photo's cell offers of it.
    fn photo_menu(&self, ui: &mut Ui, (r, c): (usize, usize), asked: &mut Asked) {
        let Some(v) = self.value(r, c) else { return };
        if self.is_photo(c) && self.can(r, c).is_ok() {
            if ui.button(t(msg!("Load Photo…"))).clicked() {
                asked.photos = Some((r, c));
                ui.close();
            }
            if ui.add_enabled(!v.is_null(), egui::Button::new(t(msg!("Clear Photo")))).clicked() {
                asked.set.extend(self.set(r, c, Value::Null));
                ui.close();
            }
            ui.separator();
        }
    }

    /// What a right click on a cell offers of the schedule, before what it offers of the row's elements.
    fn cell_menu(&self, ui: &mut Ui, view: &View, asked: &mut Asked) {
        let Some((r, c)) = view.menu_at else { return };
        if self.value(r, c).is_none() {
            return;
        }
        self.photo_menu(ui, (r, c), asked);
        if self.open
            && let Some((_, f)) = self.field(c)
            && let Some(change) = schedstyle::menu(ui, self.m, self.sc, &self.place(r, &f.name))
        {
            asked.change = Some(change);
        }
        for (label, keep) in [(msg!("Filter by This Value"), true), (msg!("Leave Out This Value"), false)] {
            // A register's cell is one revision's number, and its field all the sheet's.
            if ui.add_enabled(self.open && !self.registers(c), egui::Button::new(t(label))).clicked() {
                asked.change = self.filtered(r, c, keep);
                ui.close();
            }
        }
        ui.separator();
    }
}

impl BimApp {
    /// Runs `schedule` on the one on screen with `change`: one every project has becomes the project's by it.
    pub(crate) fn change_schedule(&mut self, mut change: Value) -> bool {
        let Some((_, sc)) = self.shown_schedule() else { return false };
        change["name"] = json!(sc.name);
        self.run("schedule", change).is_some()
    }

    /// How the schedule on screen is looked at: kept by its tab, the sheet's for one typed in there, whose rows are its own.
    pub(crate) fn schedule_view(&mut self) -> &mut View {
        self.schedule_views.entry(self.tab_sheet()).or_default()
    }

    /// Whether something is being written in the schedule on screen.
    pub(crate) fn schedule_writes(&self) -> bool {
        self.schedule_views.get(&self.tab_sheet()).is_some_and(|v| v.rename.is_some() || v.above.is_some() || v.edit.is_some())
    }

    /// Escape in the schedule on screen: what is being written is given up, else the cells picked are let go. (A field has
    /// lost the keyboard by then, and left to itself would write what it holds.)
    pub(crate) fn schedule_escape(&mut self) {
        let Some(view) = self.schedule_views.get_mut(&self.tab_sheet()) else { return };
        let (heading, cell) = (view.rename.take().is_some() || view.above.take().is_some(), view.edit.take());
        // The keys go on from the cell left.
        view.back = cell.is_some();
        if !heading && cell.is_none() {
            view.at = None;
        }
    }

    /// Whether the keyboard is the schedule's grid's: no text is typed there, so Undo and Redo are the project's, and Ctrl+F
    /// finds in the schedule.
    pub(crate) fn schedule_has_keys(&self, ctx: &egui::Context) -> bool {
        let keys = self.schedule_views.get(&self.tab_sheet()).and_then(|v| v.keys);
        keys.is_some_and(|id| ctx.memory(|m| m.has_focus(id)))
    }

    /// The schedule on screen: its name and controls, its grid, and what the cells picked come to.
    pub(crate) fn schedule(&mut self, ui: &mut Ui) {
        if let Some(id) = self.showing_panel_schedule() {
            return self.panel_schedule_view(ui, id);
        }
        if let Some(id) = self.showing_rebar_detail() {
            return self.rebar_detail_view(ui, id);
        }
        if let Some(id) = self.showing_column_schedule() {
            return self.column_schedule_view(ui, id);
        }
        if let Some(id) = self.showing_graphic_schedule() {
            return self.graphic_schedule_view(ui, id);
        }
        let Some((id, sc)) = self.shown_schedule() else { return };
        let mut view = self.schedule_views.remove(&self.sheet).unwrap_or_default();
        let model = Arc::clone(&self.session.model);
        let made = look(&model, id, &sc, view.hidden);
        let (groups, lists) = (self.context_items(), self.menu_lists());
        let mut asked = Asked::default();
        Frame::new().fill(pal().surface).inner_margin(egui::Margin { left: 12, right: 6, top: 10, bottom: 4 }).show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            let ground = ui.interact(ui.max_rect(), ui.scope_id().with("schedule menu"), Sense::click());
            context::menu(&ground, &groups, &lists, &mut asked.action);
            let mut table_rect = Rect::NOTHING;
            let table = made.as_ref().ok().cloned();
            let marks = checks::Marks::of(&model, id, &sc, table.as_ref(), &mut view);
            self.schedule_bar(ui, &sc, &mut view, table.as_deref(), &mut asked);
            // Its own page lists everything; its sheets, less.
            if sc.visible_in.as_ref().is_some_and(schedule::VisibleIn::is_sheet) {
                let said = if sc.category() == "keynote" {
                    t("On a sheet, this lists only the notes tagged in that sheet's views.")
                } else {
                    t("On a sheet, this lists only what that sheet's plans show.")
                };
                ui.label(RichText::new(said).color(pal().muted));
            }
            // A schedule of areas whose walls moved since says so before its numbers are read.
            if sc.category() == "area" {
                self.areas_moved_note(ui, &sc);
            }
            // A column just added is in the table drawn now: the table kept for this state of the project is this frame's.
            let added = self.schedule_note(ui, &sc).then(|| self.shown_schedule()).flatten();
            let (model, sc, made) = match added {
                Some((_, sc)) => {
                    let model = Arc::clone(&self.session.model);
                    let made = look(&model, id, &sc, view.hidden);
                    (model, sc, made)
                }
                None => (Arc::clone(&model), sc.clone(), made),
            };
            let table = made.as_ref().ok().cloned();
            match table {
                None => {
                    ui.label(made.err().unwrap_or_default());
                }
                Some(table) if table.rows.is_empty() => {
                    let name = self.view_name(self.sheet);
                    ui.label(RichText::new(tf("No rows yet: the {} is empty.", &[&name.to_lowercase()])).color(pal().muted));
                }
                Some(table) => {
                    let held = ribbon::Held::new(Arc::clone(&model), sc.clone(), table, marks, &view, &self.selection);
                    let shown = held.shown();
                    let count = shown.table.ids.iter().map(Vec::len).sum();
                    let reads = Reads { m: &model, sc: &sc, count, show_units: self.show_units, cased: view.dressed };
                    view.catch_up(&shown);
                    let below = 22.0;
                    let size = vec2(ui.available_width(), (ui.available_height() - below).max(60.0));
                    ui.allocate_ui(size, |ui| {
                        table_rect = self.schedule_cells(ui, &shown, &reads, &mut view, &mut asked, &groups, &lists);
                    });
                    if asked.replace {
                        asked.set.extend(edit::replace(&shown, &reads, &view.find, &view.replace));
                    }
                    status(ui, &shown, &reads, &view);
                    if let Some((r, c)) = asked.photos {
                        self.load_photos(ui.ctx(), &shown, r, c);
                    }
                }
            }
            // A click on the schedule's empty ground drops the pick, as Escape does: Properties shows the schedule again. Its
            // headings and totals are the table's, not empty ground.
            if ground.clicked()
                && asked.pick.is_none()
                && let Some(at) = ground.interact_pointer_pos()
                && !table_rect.contains(at)
            {
                view.at = None;
                asked.pick = Some((Vec::new(), Modifiers::NONE));
            }
        });
        self.schedule_views.insert(self.sheet, view);
        self.schedule_asked(ui.ctx(), asked);
    }

    /// Does what was asked of the schedule on screen, in its grid or on the ribbon.
    fn schedule_asked(&mut self, ctx: &egui::Context, asked: Asked) {
        if let Some(pick) = asked.pick {
            self.pending_pick = Some(pick);
        }
        if let Some((tab, field)) = asked.dialog {
            self.open_schedule_properties(tab, field, asked.opens);
        }
        if let Some(change) = asked.change
            && self.change_schedule(change)
        {
            ctx.request_repaint();
        }
        if let Some(at) = asked.photo_column {
            self.add_photo_column(at);
            ctx.request_repaint();
        }
        if !asked.set.is_empty() {
            self.write_cells(&asked.set);
            ctx.request_repaint();
        }
        if let Some(said) = asked.said {
            self.status = crate::Status { text: said, error: false, folders: Vec::new() };
        }
        if let Some(action) = asked.action {
            self.act(action);
        }
        if let Some(then) = asked.then {
            then(self);
        }
    }

    /// The schedule's name, what its checks and its snapshot say, and Find; what is done to it is on its tab ([`ribbon`]).
    fn schedule_bar(&mut self, ui: &mut Ui, sc: &Schedule, view: &mut View, table: Option<&Table>, asked: &mut Asked) {
        let name = self.view_name(self.sheet);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(&name).heading());
            ui.add_space(12.0);
            self.check_status(ui, sc, view, table, asked);
            let find = UiId::unique("schedule-find");
            let typed = ui.add(TextEdit::singleline(&mut view.find).id(find).desired_width(150.0).hint_text(t(msg!("Find in schedule"))));
            typed.widget_info(|| WidgetInfo {
                label: Some(t(msg!("Find in schedule")).to_string()),
                ..WidgetInfo::text_edit(true, "", &view.find, "")
            });
            let again = typed.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if again && let Some(table) = table {
                let model = Arc::clone(&self.session.model);
                let reads = Reads { m: &model, sc, count: table.ids.iter().map(Vec::len).sum(), show_units: self.show_units, cased: false };
                let back = ui.input(|i| i.modifiers.shift);
                if let Some(at) = next_match(table, &reads, &view.find, view.at, back) {
                    view.selected_only = false;
                    view.go(at, false);
                    asked.pick = table.ids.get(at.0).map(|ids| (ids.clone(), Modifiers::NONE));
                }
                typed.request_focus();
            }
            if !view.find.trim().is_empty() && sc.takeoff.is_none() {
                let with = ui.add(TextEdit::singleline(&mut view.replace).desired_width(110.0).hint_text(t(msg!("Replace with"))));
                with.widget_info(|| WidgetInfo {
                    label: Some(t(msg!("Replace with")).to_string()),
                    ..WidgetInfo::text_edit(true, "", &view.replace, "")
                });
                let tip = t(msg!("Replace it in every cell that can be typed in, as one undo step"));
                asked.replace = ui.button(t(msg!("Replace All"))).on_hover_text(tip).clicked();
            }
            ui.label(RichText::new(format!("{:.0} %", view.zoom * 100.0)).color(pal().muted));
        });
        ui.add_space(6.0);
    }

    /// Opens the plan the selected elements are in, zoomed to them.
    pub(crate) fn highlight_in_model(&mut self) {
        if let Some((level, [lo, hi])) = bimcraft_core::inquiry::shown(&self.session.model, &self.selection) {
            self.open_sheet(crate::Sheet::Plan(level));
            self.canvas.show(level, lo, hi);
        }
    }

    /// The grid. Where on screen its table is.
    #[allow(clippy::too_many_arguments)]
    fn schedule_cells(
        &mut self,
        ui: &mut Ui,
        shown: &Shown,
        reads: &Reads,
        view: &mut View,
        asked: &mut Asked,
        groups: &[Vec<context::Item>],
        lists: &context::Lists,
    ) -> Rect {
        let table = shown.table;
        let k = view.zoom;
        let mut edges = vec![0.0];
        for w in widths(ui, view, table, reads) {
            edges.push(edges.last().copied().unwrap_or(0.0) + w * k);
        }
        view.frozen = view.frozen.min(table.columns.len());
        // Columns that stay leave at least half the window to the rest.
        let room = ui.available_width() / 2.0;
        let frozen = (0..=view.frozen).rev().find(|n| edges.get(*n).is_some_and(|w| *w <= room)).unwrap_or(0);
        if view.above.as_ref().is_some_and(|(_, to, _)| *to > table.columns.len()) {
            view.above = None;
        }
        let over = groups::tall(shown, view) * k;
        let (row, foot, head, gutter) = (photos::row(table) * k, ROW * k, HEAD * k + over, GUTTER * k);
        let written = |c: usize| view.above.as_ref().is_some_and(|(from, to, _)| (*from..*to).contains(&c));
        let under: Vec<bool> = table.columns.iter().enumerate().map(|(c, column)| column.over.is_some() || written(c)).collect();
        // Rows alone, of a part of the table, are in no groups.
        let bands: Vec<usize> = if view.selected_only { Vec::new() } else { table.bands.iter().map(|b| b.before).collect() };
        let last = shown.rows.len().saturating_sub(1);
        if view.at.is_some_and(|(r, c)| r > last || c >= table.columns.len()) {
            view.at = None;
        }
        view.to = (view.to.0.min(last), view.to.1.min(table.columns.len().saturating_sub(1)));
        // Picked elsewhere (a plan, the browser): its first row comes into sight.
        if view.seen != self.selection {
            let mine = view.at.is_some()
                && view.range().is_some_and(|[(r0, r1), _]| (r0..=r1).any(|r| shown.ids(r).iter().any(|id| shown.selected.contains(id))));
            if !mine && let Some(r) = (0..shown.rows.len()).find(|r| shown.ids(*r).iter().any(|id| shown.selected.contains(id))) {
                view.at = Some((r, 0));
                view.to = (r, 0);
                view.reveal = true;
            }
            view.seen = self.selection.clone();
        }
        let feet = usize::from(table.totals.is_some()) + bands.len();
        let content =
            vec2(gutter + edges.last().copied().unwrap_or(0.0) + 24.0, head + shown.rows.len() as f32 * row + feet as f32 * foot + 24.0);
        let sight = ui.available_size();
        let source = ScrollSource { drag: DragScroll::Never, ..ScrollSource::default() };
        let grid = ui.scope_id().with("schedule grid");
        view.keys = Some(grid);
        let mut rect = Rect::NOTHING;
        let mut area = ScrollArea::both().id_salt("schedule scroll").auto_shrink([false, false]).scroll_source(source);
        if let Some(to) = view.scroll.take() {
            // The scroll area still has the size from before the zoom, and would spring back to it.
            ui.spacing_mut().scroll.kinetic.rubber_band = false;
            area = area.scroll_offset(to.min(content - sight).max(egui::Vec2::ZERO));
        }
        area.show_viewport(ui, |ui, _| {
            ui.set_min_size(content);
            let origin = ui.min_rect().min;
            let lay =
                Lay { clip: ui.clip_rect(), origin, edges, frozen, rows: shown.rows.len(), row, foot, head, over, under, gutter, bands };
            rect = Rect::from_min_size(lay.clip.min, vec2(gutter + lay.width(), content.y - 24.0)).intersect(lay.clip);
            if view.reveal {
                view.reveal = false;
                let cell = lay.cell(view.to.0, view.to.1);
                let left = if view.to.1 < frozen { cell.left().max(lay.held()) } else { cell.left() - (lay.held() - lay.clip.left()) };
                ui.scroll_to_rect(Rect::from_min_max(pos2(left, cell.top() - head), cell.max), None);
            }
            let body = Rect::from_min_max(pos2(lay.clip.left(), lay.clip.top() + head), rect.max);
            let cells = ui.interact(body, grid, Sense::click_and_drag());
            if std::mem::take(&mut view.back) {
                cells.request_focus();
            }
            self.schedule_body(ui, &lay, shown, reads, view);
            self.schedule_pointer(ui, &lay, shown, &cells, view, asked);
            if cells.double_clicked() && !self.passive && cells.interact_pointer_pos().and_then(|p| lay.cell_at(p)).is_some() {
                edit::begin(shown, reads, view, None, asked);
            }
            cells.context_menu(|ui| {
                shown.cell_menu(ui, view, asked);
                context::menu_body(ui, groups, lists, &mut asked.action);
            });
            zoom(ui, &lay, view);
            if !self.passive {
                edit::handle(ui, &cells, &lay, shown, reads, view, asked);
                edit::field(ui, &cells, &lay, shown, view, asked);
            }
            self.schedule_headings(ui, &lay, shown, reads, view, asked);
            if !self.passive {
                if cells.has_focus() && view.edit.is_none() && view.rename.is_none() && view.above.is_none() {
                    edit::keys(ui, shown, reads, view, asked);
                }
                keys(ui, &cells, &lay, shown, view, asked);
            }
        });
        rect
    }

    /// The rows in sight, and the totals under the last.
    fn schedule_body(&mut self, ui: &mut Ui, lay: &Lay, shown: &Shown, reads: &Reads, view: &View) {
        let (table, k) = (shown.table, view.zoom);
        let size = 13.0 * k;
        let app = &shown.sc.appearance;
        // On its sheet it is ink on paper, whatever the window's look.
        let (ground, text, dim) =
            if view.dressed { (Color32::WHITE, Color32::BLACK, Color32::from_gray(150)) } else { (pal().surface, pal().text, pal().muted) };
        let rule = Stroke::new(1.0, if view.dressed { Color32::from_gray(200) } else { pal().border });
        let columns = lay.shown();
        let range = view.range();
        let find = view.find.trim().to_lowercase();
        let edge = (lay.clip.left() + lay.gutter + lay.width()).min(lay.clip.right());
        // What single rows, columns and cells are styled as shows however the grid is drawn; the formats as on its sheet.
        let dress = schedule::overrides::Dress::of(shown.m, shown.sc, schedule::overrides::On::Screen);
        let dress = if view.dressed { dress } else { dress.plain() };
        let hovered = ui.input(|i| i.pointer.hover_pos()).filter(|p| lay.clip.contains(*p) && p.y > lay.clip.top() + lay.head);
        // The columns that stay are drawn last, over the ones that scroll under them.
        for r in lay.in_sight() {
            let Some(row) = shown.rows.get(r).and_then(|r| table.rows.get(*r)) else { continue };
            let ids = shown.ids(r);
            let picked = ids.iter().any(|id| shown.selected.contains(id));
            let (y0, y1) = lay.down(r);
            let below = lay.clip.top() + lay.head;
            let band = Rect::from_min_max(pos2(lay.clip.left(), y0.max(below)), pos2(edge, y1));
            if !band.is_positive() {
                continue;
            }
            let looks = shown.rows.get(r).map(|r| dress.row(table, *r, row)).unwrap_or_default();
            for &c in columns.iter().rev() {
                let (Some(column), Some(v)) = (table.columns.get(c), row.get(c)) else { continue };
                let (cell, sight) = (lay.cell(r, c), lay.seen(c, true));
                let area = cell.intersect(sight);
                if !area.is_positive() {
                    continue;
                }
                let hidden = shown.field(c).is_some_and(|(_, f)| f.hidden);
                let look = looks.get(c).cloned().unwrap_or_default();
                let fill = if view.dressed {
                    let stripe = if r % 2 == 1 { app.stripe } else { app.stripe_other };
                    look.background.or(stripe).or(app.cell.background).map_or(ground, ink)
                } else {
                    look.background.map_or(ground, ink)
                };
                let painter = ui.painter();
                painter.rect_filled(area, 0.0, fill);
                if picked {
                    painter.rect_filled(area, 0.0, ui.visuals().selection.bg_fill.gamma_multiply(0.35));
                }
                let mark = shown.rows.get(r).and_then(|r| shown.marks.cell(*r, c));
                if let Some(mark) = &mark {
                    painter.rect_filled(area, 0.0, mark.tint());
                    if mark.fails() {
                        let at = pos2(area.right(), area.top());
                        let corner = vec![at - vec2(7.0 * k, 0.0), at, at + vec2(0.0, 7.0 * k)];
                        painter.add(egui::Shape::convex_polygon(corner, pal().error, Stroke::NONE));
                    }
                }
                if range.is_some_and(|[(r0, r1), (c0, c1)]| (r0..=r1).contains(&r) && (c0..=c1).contains(&c)) {
                    painter.rect_filled(area, 0.0, pal().accent.gamma_multiply(0.16));
                }
                let said = reads.cell(column, v);
                if !find.is_empty() && said.to_lowercase().contains(&find) {
                    painter.rect_filled(area.shrink(1.0), 2.0, Color32::from_rgb(255, 214, 64).gamma_multiply(0.45));
                }
                let color = if hidden {
                    dim
                } else {
                    look.text_color.map_or_else(|| if view.dressed { text } else { look.background.map_or(text, legible) }, ink)
                };
                let alignment = look.alignment.unwrap_or(column.alignment);
                let can = shown.can(r, c);
                let color = if can.is_err() && !view.dressed { edit::muted(color) } else { color };
                let photo = if column.kind == Kind::Image { bimcraft_core::photos::of_row(shown.m, ids, &column.field) } else { None };
                let whole = match photo {
                    Some((_, photo)) => {
                        photos::draw(&mut self.pictures, ui, photo, cell, area, alignment, k);
                        false
                    }
                    None => write(ui, cell, sight, &said, size, color, alignment, look.bold || picked),
                };
                let empty = column.kind == Kind::Image && photo.is_none() && can.is_ok() && !self.passive;
                if empty && view.at.is_some() && view.to == (r, c) {
                    write(ui, cell, sight, t(photos::HINT), 11.0 * k, dim, Alignment::Center, false);
                }
                ui.painter().vline(area.right(), area.y_range(), rule);
                ui.painter().hline(area.x_range(), area.bottom(), rule);
                let about = ui.interact(area, ui.scope_id().with(("cell", r, c)), Sense::hover());
                about.widget_info(|| WidgetInfo::selected(Role::Button, true, picked, &said));
                let mut tip: Vec<String> = Vec::new();
                tip.extend((!whole).then(|| said.clone()));
                tip.extend(mark.map(|mark| mark.tip(shown, reads, column)));
                tip.extend(empty.then(|| t(photos::TIP).to_string()));
                tip.extend(can.err().map(|why| t(why).to_string()));
                if !tip.is_empty() {
                    about.on_hover_text(tip.join("\n"));
                }
            }
            // Its number down the side, which picks the whole row.
            let number = Rect::from_min_max(pos2(lay.clip.left(), y0), pos2(lay.clip.left() + lay.gutter, y1));
            let sight = Rect::from_min_max(pos2(lay.clip.left(), below), lay.clip.max);
            ui.painter().with_clip_rect(sight.intersect(ui.clip_rect())).rect_filled(number, 0.0, pal().panel);
            if let Some(mark) = shown.rows.get(r).and_then(|r| shown.marks.row(*r)) {
                let seen = number.intersect(sight);
                ui.painter().rect_filled(seen, 0.0, mark.tint());
                ui.interact(seen, ui.scope_id().with(("row", r)), Sense::hover()).on_hover_text(mark.said(shown.sc));
            }
            write(ui, number, sight, &(r + 1).to_string(), 11.0 * k, pal().muted, Alignment::Right, false);
            if hovered.is_some_and(|p| band.contains(p)) && !self.passive {
                ui.painter().rect_filled(band, 0.0, pal().accent.gamma_multiply(0.08));
            }
            self.schedule_rows.push((self.sheet, band, ids.to_vec()));
        }
        if let Some(totals) = &table.totals {
            for &c in columns.iter().rev() {
                let (Some(column), Some(v)) = (table.columns.get(c), totals.get(c)) else { continue };
                let (cell, sight) = (lay.cell(lay.rows, c), lay.seen(c, true));
                let area = cell.intersect(sight);
                if !area.is_positive() {
                    continue;
                }
                let fill = if view.dressed { app.total.background.map_or(ground, ink) } else { pal().bar };
                ui.painter().rect_filled(area, 0.0, fill);
                let said = reads.total(c, column, v);
                write(ui, cell, sight, &said, size, text, column.total_alignment, true);
                ui.painter().hline(area.x_range(), area.top(), Stroke::new(1.5, if view.dressed { text } else { pal().muted }));
                let about = ui.interact(area, ui.scope_id().with(("total", c)), Sense::hover());
                about.widget_info(|| WidgetInfo::labeled(Role::Label, true, &said));
            }
        }
        // Where the columns that stay end.
        if lay.frozen > 0 && lay.held() < edge {
            let last = if table.totals.is_some() { lay.rows } else { lay.rows.saturating_sub(1) };
            let foot = lay.cell(last, 0).bottom().min(lay.clip.bottom());
            ui.painter().vline(lay.held(), lay.clip.top()..=foot, Stroke::new(1.5, pal().muted));
        }
        groups::draw(ui, lay, shown, reads, view);
    }

    /// Clicks and drags over the cells: a cell, a range of them, whole rows by their numbers; each picks what its rows list.
    fn schedule_pointer(&mut self, ui: &Ui, lay: &impl Cells, shown: &Shown, cells: &Response, view: &mut View, asked: &mut Asked) {
        if lay.rows() == 0 {
            return;
        }
        let last = lay.columns().saturating_sub(1);
        let on = |p: Pos2| lay.at(p);
        if cells.hovered() && ui.input(|i| i.pointer.hover_pos()).is_some_and(|p| lay.lettering(0).is_none() || on(p).is_some()) {
            ui.ctx().set_cursor_icon(CursorIcon::Cell);
        }
        if cells.secondary_clicked() {
            view.menu_at = cells.interact_pointer_pos().and_then(on);
        }
        if cells.clicked()
            && let Some(p) = cells.interact_pointer_pos()
            && let Some((r, c)) = on(p)
        {
            cells.request_focus();
            let keys = canvas::click_modifiers(ui);
            if lay.numbers(p) {
                (view.at, view.to) = (Some((r, 0)), (r, last));
            } else {
                (view.at, view.to) = (Some((r, c)), (r, c));
            }
            asked.pick = Some((shown.ids(r).to_vec(), keys));
        }
        if cells.drag_started_by(egui::PointerButton::Primary)
            && let Some(p) = ui.input(|i| i.pointer.press_origin())
            && let Some((r, c)) = on(p)
        {
            cells.request_focus();
            (view.at, view.to) = if lay.numbers(p) { (Some((r, 0)), (r, last)) } else { (Some((r, c)), (r, c)) };
        }
        let from = ui.input(|i| i.pointer.press_origin()).and_then(on);
        if cells.dragged_by(egui::PointerButton::Primary)
            && from.is_some()
            && let Some(p) = cells.interact_pointer_pos()
        {
            let (r, c) = lay.nearest(p, view.to);
            let to = (r, if view.to.1 == last && view.at.is_some_and(|a| a.1 == 0) && lay.numbers(p) { last } else { c });
            if to != view.to {
                view.to = to;
                view.reveal = lay.scrolls(p);
            }
            ui.ctx().request_repaint();
        }
        if cells.drag_stopped() && view.at.is_some() {
            asked.pick = Some((picked_ids(shown, view), Modifiers::NONE));
        }
    }

    /// The headings: a click picks a column's cells, a drag moves it, its right edge makes it wider, and its button and a right
    /// click offer the rest.
    fn schedule_headings(&mut self, ui: &mut Ui, lay: &Lay, shown: &Shown, reads: &Reads, view: &mut View, asked: &mut Asked) {
        let k = view.zoom;
        let last = lay.rows.saturating_sub(1);
        let heading = &shown.sc.appearance.heading;
        let fill = if view.dressed { heading.background.map_or(Color32::WHITE, ink) } else { pal().bar };
        let text = if view.dressed { Color32::BLACK } else { pal().text };
        let mut gap = None;
        for &c in lay.shown().iter().rev() {
            let Some(column) = shown.table.columns.get(c) else { continue };
            let (cell, sight) = (lay.heading(c), lay.seen(c, false));
            let area = cell.intersect(sight);
            if !area.is_positive() {
                continue;
            }
            let hidden = shown.field(c).is_some_and(|(_, f)| f.hidden);
            ui.painter().rect_filled(area, 0.0, fill);
            if view.range().is_some_and(|[(r0, r1), (c0, c1)]| r0 == 0 && r1 == last && last > 0 && (c0..=c1).contains(&c)) {
                ui.painter().rect_filled(area, 0.0, pal().accent.gamma_multiply(0.2));
            }
            let id = ui.scope_id().with(("heading", c));
            let said = reads.heading(column);
            if let Some((_, typed)) = view.rename.as_mut().filter(|(i, _)| *i == c) {
                let field = ui.put(area.shrink(1.0), TextEdit::singleline(typed).id(id.with("rename")));
                field.widget_info(|| WidgetInfo::text_edit(true, "", "", t(msg!("Heading"))));
                if field.lost_focus() {
                    let typed = typed.trim().to_string();
                    asked.change = shown.with(c, |f| f.heading = (!typed.is_empty() && typed != f.name).then_some(typed));
                    view.rename = None;
                } else if !field.has_focus() {
                    field.request_focus();
                }
                continue;
            }
            let grab = ui.interact(area, id, Sense::click_and_drag());
            grab.widget_info(|| WidgetInfo::labeled(Role::ColumnHeader, true, &said));
            let button = 15.0 * k;
            let label = Rect::from_min_max(cell.min, pos2(cell.right() - button, cell.bottom()));
            write(ui, label, sight, &said, 13.0 * k, if hidden { pal().muted } else { text }, column.heading_alignment, true);
            // Which way it sorts, or the button for what else it does.
            let sorted = shown.field(c).and_then(|(_, f)| shown.sc.sort.iter().find(|s| s.field == f.name)).map(|s| s.descending);
            let more =
                Rect::from_min_max(pos2(cell.right() - button - 2.0, cell.top()), pos2(cell.right() - 4.0, cell.bottom())).intersect(sight);
            if more.is_positive() {
                let r = ui.interact(more, id.with("more"), Sense::click());
                r.widget_info(|| WidgetInfo::labeled(Role::Button, true, tf("Column: {}", &[&said])));
                let color = if r.hovered() || sorted.is_some() { pal().accent_ink } else { pal().muted };
                arrow(ui, more.center(), 3.5 * k, sorted != Some(false), color);
                egui::Popup::menu(&r).show(|ui| shown.heading_menu(ui, c, view, asked));
            }
            grab.context_menu(|ui| shown.heading_menu(ui, c, view, asked));
            if grab.clicked() {
                // With Shift, every column from the one picked before; the arrows go on from there.
                let from = view.at.filter(|_| ui.input(|i| i.modifiers.shift)).map_or(c, |(_, from)| from);
                (view.at, view.to) = (Some((0, from)), (last, c));
                view.back = true;
            }
            if grab.dragged() && shown.open {
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                gap = ui.input(|i| i.pointer.interact_pos()).map(|p| lay.gap_at(p.x));
            }
            if grab.drag_stopped()
                && shown.open
                && let Some(p) = ui.input(|i| i.pointer.interact_pos())
            {
                asked.change = shown.moved(c, lay.gap_at(p.x)).or(asked.change.take());
            }
            // Its right edge, over the heading beside it.
            let side = Rect::from_min_max(pos2(cell.right() - 4.0, cell.top()), pos2(cell.right() + 3.0, cell.bottom())).intersect(sight);
            if side.is_positive() && shown.open {
                let edge = ui.interact(side, id.with("edge"), Sense::click_and_drag());
                edge.widget_info(|| WidgetInfo::labeled(Role::Button, true, tf("Width of {}", &[&said])));
                if edge.hovered() || edge.dragged() {
                    ui.ctx().set_cursor_icon(CursorIcon::ResizeColumn);
                }
                if edge.dragged() {
                    let was = view.wide.filter(|(i, _)| *i == c).map_or(cell.width() / k, |(_, w)| w);
                    view.wide = Some((c, (was + edge.drag_delta().x / k).clamp(12.0, 4000.0)));
                }
                if edge.drag_stopped()
                    && let Some((_, w)) = view.wide.take()
                {
                    // To the half millimetre, as widths on paper are typed.
                    let mm = (f64::from(w / PER_MM) * 2.0).round() / 2.0;
                    asked.change = shown.with(c, |f| f.width_mm = Some(mm.clamp(1.0, 2000.0)));
                }
                if edge.double_clicked() {
                    asked.change = shown.with(c, |f| f.width_mm = None);
                }
            }
            ui.painter().vline(area.right(), area.y_range(), Stroke::new(1.0, pal().border));
        }
        groups::headings(ui, lay, shown, view, asked);
        let corner = Rect::from_min_size(lay.clip.min, vec2(lay.gutter, lay.head));
        ui.painter().rect_filled(corner, 0.0, pal().panel);
        let all = ui.interact(corner, ui.scope_id().with("every cell"), Sense::click());
        all.widget_info(|| WidgetInfo::labeled(Role::Button, true, t(msg!("Every Cell"))));
        if all.clicked() && lay.rows > 0 {
            (view.at, view.to) = (Some((0, 0)), (last, lay.columns().saturating_sub(1)));
        }
        let foot = lay.clip.top() + lay.head;
        let right = (lay.clip.left() + lay.gutter + lay.width()).min(lay.clip.right());
        ui.painter().hline(lay.clip.left()..=right, foot, Stroke::new(1.5, pal().muted));
        if let Some(gap) = gap {
            let x = if gap < lay.columns() { lay.across(gap).0 } else { lay.across(gap.saturating_sub(1)).1 };
            ui.painter().vline(x, lay.clip.y_range(), Stroke::new(2.0, pal().accent));
        }
    }
}

/// The elements the rows picked list, each once.
fn picked_ids(shown: &Shown, view: &View) -> Vec<Id> {
    let Some([(r0, r1), _]) = view.range() else { return Vec::new() };
    let mut there = HashSet::new();
    (r0..=r1).flat_map(|r| shown.ids(r)).copied().filter(|id| there.insert(*id)).collect()
}

/// A small arrow down, or up.
fn arrow(ui: &Ui, at: Pos2, half: f32, down: bool, color: Color32) {
    let way = if down { half * 0.6 } else { -half * 0.6 };
    let points = vec![at + vec2(-half, -way), at + vec2(half, -way), at + vec2(0.0, way)];
    ui.painter().add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
}

/// Ctrl with the wheel, or a pinch, anywhere over the grid: it zooms about the pointer, the cell under it staying there. Zoom to
/// Fit (Ctrl+0) puts it back.
fn zoom(ui: &Ui, lay: &Lay, view: &mut View) {
    let (by, at) = ui.input(|i| (i.zoom_delta(), i.pointer.hover_pos()));
    let Some(at) = at.filter(|_| by != 1.0 && ui.rect_contains_pointer(lay.clip)) else { return };
    let zoom = (view.zoom * by).clamp(*ZOOM.start(), *ZOOM.end());
    let by = zoom / view.zoom;
    // Over the headings, or the columns that stay, there is nothing that scrolls that way to keep in its place.
    let from = lay.clip.min;
    let at = pos2(if at.x < lay.held() { from.x } else { at.x }, if at.y < from.y + lay.head { from.y } else { at.y });
    view.scroll = Some((at - lay.origin) * by - (at - from));
    view.zoom = zoom;
    ui.ctx().request_repaint();
}

/// The keys the grid takes while it has them: arrows, Tab, Home, End and the Page keys move the cell, with Shift the range's
/// corner; Ctrl+A takes every cell, Escape lets go.
fn keys(ui: &mut Ui, cells: &Response, lay: &impl Cells, shown: &Shown, view: &mut View, asked: &mut Asked) {
    if !cells.has_focus()
        || view.follow.is_some()
        || lay.rows() == 0
        || view.rename.is_some()
        || view.above.is_some()
        || view.edit.is_some()
    {
        return;
    }
    let held = EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true };
    ui.memory_mut(|m| m.set_focus_lock_filter(cells.id, held));
    let (rows, columns, page) = (lay.rows() - 1, lay.columns().saturating_sub(1), lay.page());
    let (r, c) = view.to;
    let mut go: Option<((usize, usize), bool)> = None;
    ui.input_mut(|i| {
        // Shift first: a key asked for without it is taken with it too.
        for further in [true, false] {
            let with = if further { Modifiers::SHIFT } else { Modifiers::NONE };
            let far = with | Modifiers::COMMAND;
            for (keys, key, to) in [
                (with, Key::ArrowUp, (r.saturating_sub(1), c)),
                (with, Key::ArrowDown, ((r + 1).min(rows), c)),
                (with, Key::ArrowLeft, (r, c.saturating_sub(1))),
                (with, Key::ArrowRight, (r, (c + 1).min(columns))),
                (with, Key::PageUp, (r.saturating_sub(page), c)),
                (with, Key::PageDown, ((r + page).min(rows), c)),
                (with, Key::Home, (r, 0)),
                (with, Key::End, (r, columns)),
                (far, Key::Home, (0, 0)),
                (far, Key::End, (rows, columns)),
                (far, Key::ArrowUp, (0, c)),
                (far, Key::ArrowDown, (rows, c)),
            ] {
                if i.consume_key(keys, key) {
                    go = Some((to, further));
                }
            }
        }
        // Along the row, and on to the next one.
        if i.consume_key(Modifiers::SHIFT, Key::Tab) {
            go = Some((if c > 0 { (r, c - 1) } else { (r.saturating_sub(1), if r > 0 { columns } else { 0 }) }, false));
        }
        if i.consume_key(Modifiers::NONE, Key::Tab) {
            go = Some((if c < columns { (r, c + 1) } else { ((r + 1).min(rows), if r < rows { 0 } else { columns }) }, false));
        }
    });
    if let Some((to, further)) = go {
        let row = view.range().map(|[rows, _]| rows);
        view.go(to, further);
        if view.range().map(|[rows, _]| rows) != row {
            asked.pick = Some((picked_ids(shown, view), Modifiers::NONE));
        }
    }
    if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::A)) {
        (view.at, view.to) = (Some((0, 0)), (rows, columns));
    }
    if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) {
        ui.memory_mut(|m| m.request_focus(UiId::unique("schedule-find")));
    }
    if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        view.at = None;
        cells.surrender_focus();
        asked.pick = Some((Vec::new(), Modifiers::NONE));
    }
}

/// The next cell after `from` that says `what`, in any case, row by row and round again; the one before, `back`.
fn next_match(table: &Table, reads: &Reads, what: &str, from: Option<(usize, usize)>, back: bool) -> Option<(usize, usize)> {
    let what = what.trim().to_lowercase();
    let columns = table.columns.len();
    let all = table.rows.len().checked_mul(columns).filter(|n| *n > 0 && !what.is_empty())?;
    let start = from.map_or(if back { 0 } else { all - 1 }, |(r, c)| (r * columns + c).min(all - 1));
    (1..=all).map(|n| if back { (start + all - n) % all } else { (start + n) % all }).map(|n| (n / columns, n % columns)).find(|(r, c)| {
        let cell = table.columns.get(*c).zip(table.rows.get(*r).and_then(|row| row.get(*c)));
        cell.is_some_and(|(column, v)| reads.cell(column, v).to_lowercase().contains(&what))
    })
}

/// Under the grid: how many rows there are, and what the cells picked come to.
fn status(ui: &mut Ui, shown: &Shown, reads: &Reads, view: &View) {
    let mut said = vec![tf("Rows: {}", &[&shown.rows.len().to_string()])];
    if let Some(a) = view.range().and_then(|range| added(shown.table, shown.rows, range)) {
        said.push(tf("Count: {}", &[&a.filled.to_string()]));
        if a.numbers > 0 {
            let show = |x: f64| match a.column.and_then(|c| shown.table.columns.get(c)) {
                Some(c) => reads.value(c, c.format.as_ref(), &json!(x)),
                None => format!("{}", (x * 1000.0).round() / 1000.0),
            };
            said.push(tf("Sum: {}", &[&show(a.sum)]));
            said.push(tf("Average: {}", &[&show(a.sum / a.numbers as f64)]));
        }
    }
    let rect = ui.available_rect_before_wrap();
    let font = FontId::proportional(12.0);
    let galley = ui.painter().layout_no_wrap(said.join("    "), font.clone(), pal().muted);
    let at = pos2(rect.left() + 2.0, rect.top() + 3.0);
    let r = ui.interact(Rect::from_min_size(at, galley.size()), ui.scope_id().with("schedule status"), Sense::hover());
    r.widget_info(|| WidgetInfo::labeled(Role::Label, true, said.join("    ")));
    ui.painter().text(at, Align2::LEFT_TOP, said.join("    "), font, pal().muted);
}
