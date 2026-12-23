//! A graphical column schedule on a sheet: the levels as lines across, each place's columns as strips between them with their types
//! lettered up them, and their locations in a row of cells underneath; in rows of as many columns as the view says. Heights are at the
//! view's scale; a strip's width is its type's at that scale, within what reads.

use super::{CELL_TEXT, INK, PAD};
use crate::column_schedule::{ColumnSchedule, Layout, Stack, layout};
use crate::font;
use crate::model::{Id, Model};
use crate::pen::Pen;
use crate::render::{Drawing, PAPER, Prim, Rgb};

/// A strip's fill, and the narrowest and widest a strip is drawn, px (2 and 12 mm on paper).
const FILL: Rgb = Rgb(225, 225, 225);
const STRIP: (f32, f32) = (10.0, 60.0);
/// Room round the drawing, over the top level's line and between two rows, px.
const MARGIN: f32 = 10.0;
const ROOM: f32 = 30.0;
const GAP: f32 = 50.0;
/// A line of a location's cell, px, and the most lines it has; the rest are counted.
const LINE: f32 = 22.0;
const MAX_LINES: usize = 24;
/// The smallest a type is lettered to fit beside a short column, as a part of the full size.
const SMALLEST: f32 = 0.6;

/// A laid out schedule in px: the width of the levels' names, of a place, and the height of a row's columns and of its cells.
struct Plan {
    said: Layout,
    k: f64,
    names: f32,
    cell: f32,
    tall: f32,
    foot: f32,
    per_row: usize,
}

/// The lines of a place's cell.
fn lines(s: &Stack) -> Vec<String> {
    if s.locations.len() <= MAX_LINES {
        return s.locations.clone();
    }
    let mut out: Vec<String> = s.locations.iter().take(MAX_LINES - 1).cloned().collect();
    out.push(format!("+{}", s.locations.len() - out.len()));
    out
}

fn strip(width: f64, k: f64) -> f32 {
    ((width * k) as f32).clamp(STRIP.0, STRIP.1)
}

fn plan(m: &Model, cs: &ColumnSchedule, k: f64) -> Option<Plan> {
    let said = layout(m, cs);
    if said.stacks.is_empty() {
        return None;
    }
    let wide = |t: &str| font::width(t, CELL_TEXT);
    let names = said.levels.iter().map(|(n, z)| wide(n).max(wide(&m.units.length(*z)))).fold(0.0, f32::max) + 2.0 * PAD;
    let labels = said.stacks.iter().flat_map(lines).map(|t| wide(&t)).fold(0.0, f32::max) + 2.0 * PAD;
    // A strip and the type lettered at its left.
    let widest = said.stacks.iter().flat_map(|s| &s.pieces).map(|p| strip(p.width, k)).fold(0.0, f32::max);
    let cell = labels.max(widest + 2.0 * (CELL_TEXT + 2.0 * PAD));
    let most = said.stacks.iter().map(|s| lines(s).len()).max().unwrap_or(1);
    let tall = ((said.top - said.bottom) * k) as f32;
    Some(Plan { said, k, names, cell, tall, foot: LINE * most as f32 + PAD, per_row: cs.per_row.max(1) })
}

/// The room it takes at `k` px to a millimetre, px; none with no column to draw.
pub fn size(m: &Model, cs: &ColumnSchedule, k: f64) -> Option<(u32, u32)> {
    let p = plan(m, cs, k)?;
    let rows = p.said.stacks.len().div_ceil(p.per_row) as f32;
    let across = p.said.stacks.len().min(p.per_row) as f32;
    let width = p.names + p.cell * across + 2.0 * MARGIN;
    let height = (ROOM + p.tall + p.foot + PAD) * rows + GAP * (rows - 1.0) + 2.0 * MARGIN;
    Some((width.ceil().clamp(1.0, 1e7) as u32, height.ceil().clamp(1.0, 1e7) as u32))
}

/// Schedule `cs` from its top left corner at `(x, y)` px, and which primitives each column owns, for `drawn`.
pub fn draw(d: &mut Drawing, m: &Model, cs: &ColumnSchedule, k: f64, (x, y): (f32, f32), drawn: &mut Vec<(usize, Id)>) {
    let Some(p) = plan(m, cs, k) else { return };
    let mut top = y + MARGIN;
    let left = x + MARGIN;
    let line = |d: &mut Drawing, a: (f32, f32), b: (f32, f32), pen: Pen| d.stroke(vec![a, b], pen, INK, None, false);
    for row in p.said.stacks.chunks(p.per_row) {
        let base = top + ROOM + p.tall;
        let at = |z: f64| base - ((z - p.said.bottom) * p.k) as f32;
        let first = left + p.names;
        let right = first + p.cell * row.len() as f32;
        // The levels under the columns: a line across, the name over it and the elevation below.
        let mut lettered = f32::INFINITY;
        for (name, z) in &p.said.levels {
            let h = at(*z);
            d.stroke(vec![(left, h), (right, h)], Pen::PROJECTION, INK, Some(vec![10.0, 5.0]), false);
            // A level too near the one under it keeps its line and leaves its words out.
            if lettered - h < 2.0 * LINE {
                continue;
            }
            lettered = h;
            let word = |d: &mut Drawing, t: &str, at: f32| d.text(t, (left + font::width(t, CELL_TEXT) / 2.0, at), CELL_TEXT, INK);
            word(d, name, h - LINE / 2.0);
            word(d, &m.units.length(*z), h + LINE / 2.0);
        }
        for (i, stack) in row.iter().enumerate() {
            let middle = first + p.cell * (i as f32 + 0.5);
            for piece in &stack.pieces {
                let from = d.prims.len();
                let (lo, hi, half) = (at(piece.base), at(piece.top), strip(piece.width, p.k) / 2.0);
                let ring = vec![(middle - half, hi), (middle + half, hi), (middle + half, lo), (middle - half, lo)];
                d.push(Prim::Fill { rings: vec![ring.clone()], color: FILL });
                d.stroke(ring, Pen::MEDIUM, INK, None, true);
                // Its type reads from the bottom up, at its left, smaller where the column is short.
                let fits = (lo - hi - PAD) / font::width(&piece.type_name, CELL_TEXT).max(1.0);
                let height = CELL_TEXT * fits.clamp(SMALLEST, 1.0);
                let beside = (middle - half - PAD / 2.0 - height / 2.0, (lo + hi) / 2.0);
                // On a ground of paper, so that no level's line runs through the letters.
                let (across, along) = (height / 2.0 + 2.0, font::width(&piece.type_name, height) / 2.0 + 2.0);
                let (l, r) = (beside.0 - across, (beside.0 + across).min(middle - half));
                let ground = vec![(l, beside.1 - along), (r, beside.1 - along), (r, beside.1 + along), (l, beside.1 + along)];
                d.push(Prim::Fill { rings: vec![ground], color: PAPER });
                d.text_turned(&piece.type_name, beside, height, -std::f32::consts::FRAC_PI_2, INK);
                if let Some(id) = piece.ids.first() {
                    drawn.extend((from..d.prims.len()).map(|i| (i, *id)));
                }
            }
            // Where it stands, in its cell.
            let under = base + PAD;
            for (n, t) in lines(stack).iter().enumerate() {
                d.text(t, (middle, under + PAD / 2.0 + LINE * (n as f32 + 0.5)), CELL_TEXT, INK);
            }
        }
        let (over, under) = (base + PAD, base + PAD + p.foot);
        line(d, (first, over), (right, over), Pen::MEDIUM);
        line(d, (first, under), (right, under), Pen::MEDIUM);
        for i in 0..=row.len() {
            let v = first + p.cell * i as f32;
            line(d, (v, over), (v, under), Pen::PROJECTION);
        }
        top = under + GAP;
    }
}
