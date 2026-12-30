//! A schedule on its sheet with its headings down the left or the right side ([`crate::schedule::layout`]): each field a row,
//! each element a column, every text upright. The texts, faces and looks are [`super::table_of`]'s, and so is the title's block
//! ([`super::draw_table`]). The rules keep to what they divide: `rows` stands between two elements, `columns` between two fields,
//! `header` between the headings and the elements, `totals` before the totals.

use super::{
    BorderZone, ColumnBorders, DENSITY, PHOTO, ROW, Reading, Table, draw_line, draw_lines, draw_rule, draw_table, draw_text, photo, rgb,
    table_size, wrap_text,
};
use crate::model::Model;
use crate::pen::Pen;
use crate::render::{Drawing, Prim, Rgb};
use crate::schedule::layout::Side;
use crate::schedule::{Alignment, CellLook, FrameEdges, HeadingOrientation, Rule, VerticalAlignment};

/// The narrowest an element's column is made, px, and what of a row's height a blank one takes.
const NARROW: f32 = 4.0;
const BLANK: f32 = 0.5;

const ACROSS: HeadingOrientation = HeadingOrientation::Horizontal;

/// `t` measured for its headings at a side: `widths` become its fields' heights, `row_heights` its elements' widths, `head` the
/// width of its headings and `over_h` that of the headings over them. `all`: how wide it is to be, and whether its headings are there.
pub(super) fn fitted(mut t: Table, wrap: bool, row_height_mm: Option<f64>, all: Option<(f32, bool)>) -> Table {
    let pads = 2.0 * t.pad_x;
    let n = t.headings.len();
    // The headings: as wide as the widest, or as wide as they are told to be.
    t.over_h = t.over.iter().filter_map(|(from, _, text)| Some(t.heading_faces.get(*from)?.measure(text) + pads)).fold(0.0, f32::max);
    let over = t.over_h;
    if let (true, Some(size)) = (wrap, t.heading_size) {
        for (text, face) in t.headings.iter_mut().zip(&t.heading_faces) {
            *text = wrap_text(face, text, (size - over - pads).max(1.0));
        }
    }
    let widest = t.headings.iter().zip(&t.heading_faces).map(|(text, face)| face.measure(text) + pads).fold(0.0, f32::max);
    t.head = t.heading_size.unwrap_or(0.0).max(over + widest);
    // Told how wide to be in all, the elements share what the headings leave.
    if let Some((all, headed)) = all {
        t.column = Some(((all - if headed { t.head } else { 0.0 }) / t.rows.len().max(1) as f32).max(NARROW));
        t.own_sizes.fill(None);
    }
    // Each element's column.
    let mut across = Vec::with_capacity(t.rows.len());
    let mut standing = 0.0f32;
    for j in 0..t.rows.len() {
        let own = t.own_sizes.get(j).copied().flatten();
        let kind = kind(&t, j);
        let (header, total) = (matches!(kind, Reading::Opens { .. }), kind.sums());
        let faces = if total { &t.total_faces } else { &t.cell_faces };
        let looks = t.looks.get(j);
        let Some(row) = t.rows.get_mut(j) else { continue };
        if kind == Reading::Blank {
            across.push(own.unwrap_or(ROW * BLANK));
            continue;
        }
        // A group's header runs up the table on its side.
        if header {
            let face = t.total_faces.first().unwrap_or(&t.title_face);
            standing = standing.max(face.measure(row.first().map_or("", String::as_str)) + 2.0 * t.pad_y);
            across.push(own.unwrap_or(ROW).max(face.text_height() + 2.0 * t.pad_y));
            continue;
        }
        let told = own.or(t.column.filter(|_| !total || all.is_some()));
        let mut wide = 0.0f32;
        for (i, text) in row.iter_mut().enumerate() {
            let Some(face) = faces.get(i) else { continue };
            let face = face.typed(&t.types, looks.and_then(|l| l.get(i)));
            if let (true, Some(told)) = (wrap, told) {
                *text = wrap_text(&face, text, (told - pads).max(1.0));
            }
            wide = wide.max(face.measure(text));
        }
        if t.photos.range((j, 0)..=(j, usize::MAX)).next().is_some() {
            wide = wide.max(PHOTO.0);
        }
        across.push(told.unwrap_or(wide + pads).max(NARROW));
    }
    // Each field's row: its heading, and the tallest of its cells.
    let base = row_height_mm.map_or(ROW, |mm| (mm * DENSITY) as f32);
    let mut down: Vec<f32> = (0..n)
        .map(|i| {
            let heading = t.heading_faces.get(i).zip(t.headings.get(i)).map_or(0.0, |(face, text)| face.block_height(text));
            let cells = t.rows.iter().enumerate().filter(|(j, _)| !matches!(kind(&t, *j), Reading::Opens { .. })).filter_map(|(j, row)| {
                let faces = if kind(&t, j).sums() { &t.total_faces } else { &t.cell_faces };
                let look = t.looks.get(j).and_then(|l| l.get(i));
                Some(faces.get(i)?.typed(&t.types, look).block_height(row.get(i)?))
            });
            let photo = if t.photos.keys().any(|(_, k)| *k == i) { PHOTO.1 } else { 0.0 };
            base.max(cells.fold(heading, f32::max).max(photo) + 2.0 * t.pad_y)
        })
        .collect();
    // The longest group's header fits along its column.
    let tall: f32 = down.iter().sum();
    if let Some(last) = down.last_mut().filter(|_| standing > tall) {
        *last += standing - tall;
    }
    (t.widths, t.row_heights) = (down, across);
    t
}

/// What row `j` of `t` is.
fn kind(t: &Table, j: usize) -> Reading {
    t.kinds.get(j).copied().unwrap_or(Reading::Totals)
}

/// The edges of `sizes` laid one after another from `from`.
fn edges(from: f32, sizes: &[f32]) -> Vec<f32> {
    let mut out = vec![from];
    for s in sizes {
        out.push(out.last().copied().unwrap_or(from) + s);
    }
    out
}

fn fill(d: &mut Drawing, (x0, x1): (f32, f32), (y0, y1): (f32, f32), color: Rgb) {
    d.push(Prim::Fill { rings: vec![vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)]], color });
}

/// Schedule table `t`, its headings at its side, from its top left corner at `(x, y)` px.
pub(super) fn draw(d: &mut Drawing, m: &Model, t: &Table, (x, y): (f32, f32)) {
    let (w, h) = table_size(t);
    let (x, y, w, h) = (x.round(), y.round(), w as f32, h as f32);
    let top = y + t.title_row;
    let across: f32 = t.row_heights.iter().sum();
    let left = t.side != Side::Right;
    // The headings' side from its outer edge `u`, and where the elements' columns begin.
    let aside = |u0: f32, u1: f32| if left { (x + u0, x + u1) } else { (x + across + t.head - u1, x + across + t.head - u0) };
    let body = if left { x + t.head } else { x };
    let (cols, lines) = (edges(body, &t.row_heights), edges(top, &t.widths));
    let bottom = lines.last().copied().unwrap_or(top);
    let n = t.widths.len();
    let down = |i: usize| Some((*lines.get(i)?, *lines.get(i + 1)?));
    let col = |j: usize| Some((*cols.get(j)?, *cols.get(j + 1)?));
    let own_u = |i: usize| if t.over.iter().any(|(from, to, _)| (*from..*to).contains(&i)) { t.over_h } else { 0.0 };

    for (i, face) in t.heading_faces.iter().enumerate() {
        if let (Some(bg), Some(at)) = (face.background, down(i)) {
            fill(d, aside(0.0, t.head), at, bg);
        }
    }
    let total = |j: usize| kind(t, j).sums();
    let header = |j: usize| matches!(kind(t, j), Reading::Opens { .. });
    for (j, row) in t.rows.iter().enumerate() {
        let Some(at) = col(j) else { continue };
        let stripe = if let Reading::Cells(r) = kind(t, j) { if r % 2 == 1 { t.stripe } else { t.stripe_other } } else { None };
        for i in 0..row.len() {
            let Some(line) = down(i) else { continue };
            let face = if total(j) || header(j) { t.total_faces.get(i) } else { t.cell_faces.get(i) };
            if let Some(bg) = stripe.or(face.and_then(|f| f.background)) {
                fill(d, at, line, bg);
            }
            if let Some(color) = t.looks.get(j).and_then(|l| l.get(i)).and_then(|l| l.background) {
                fill(d, at, line, rgb(color));
            }
        }
    }

    // The headings, and those over them toward the table's outer side.
    let middle = VerticalAlignment::Middle;
    for (from, to, text) in &t.over {
        let (Some((y0, _)), Some((_, y1))) = (down(*from), to.checked_sub(1).and_then(down)) else { continue };
        let (x0, x1) = aside(0.0, t.over_h);
        let face = t.heading_faces.get(*from).unwrap_or(&t.title_face);
        draw_lines(d, face, text, x0, x1 - x0, y0, y1 - y0, Alignment::Center, ACROSS, t.pad_x, middle, t.pad_y);
        let inner = if left { x1 } else { x0 };
        draw_rule(d, m, t, &t.rules.rows, Pen::FINE, true, vec![(inner, y0), (inner, y1)], false);
    }
    for (i, text) in t.headings.iter().enumerate() {
        let (Some((y0, y1)), (x0, x1)) = (down(i), aside(own_u(i), t.head)) else { continue };
        let face = t.heading_faces.get(i).unwrap_or(&t.title_face);
        let alignment = t.heading_alignments.get(i).copied().unwrap_or_default();
        let vertical = t.heading_verticals.get(i).copied().unwrap_or_default();
        draw_lines(d, face, text, x0, x1 - x0, y0, y1 - y0, alignment, ACROSS, t.pad_x, vertical, t.pad_y);
    }
    for (j, row) in t.rows.iter().enumerate() {
        let Some((x0, x1)) = col(j) else { continue };
        // A group's header reads up its column, from the foot of the table.
        if header(j) {
            let (face, text) = (t.total_faces.first().unwrap_or(&t.title_face), row.first().map_or("", String::as_str));
            let at = ((x0 + x1) / 2.0, bottom - t.pad_y - face.measure(text) / 2.0);
            let start = d.prims.len();
            draw_text(d, face, text, at.0, at.1);
            d.rotate_from(start, at, 90.0);
            continue;
        }
        for (i, text) in row.iter().enumerate() {
            let Some((y0, y1)) = down(i) else { continue };
            let (alignments, verticals, faces) = if total(j) {
                (&t.total_alignments, &t.total_verticals, &t.total_faces)
            } else {
                (&t.alignments, &t.cell_verticals, &t.cell_faces)
            };
            let look: CellLook = t.looks.get(j).and_then(|l| l.get(i)).cloned().unwrap_or_default();
            let alignment = look.alignment.unwrap_or(alignments.get(i).copied().unwrap_or_default());
            let vertical = verticals.get(i).copied().unwrap_or_default();
            if let Some(p) = t.photos.get(&(j, i)) {
                photo(d, p, [x0, y0, x1 - x0, y1 - y0], (t.pad_x.min(t.pad_y), alignment, vertical));
                continue;
            }
            let face = faces.get(i).unwrap_or(&t.title_face).typed(&t.types, Some(&look)).with_look(&look);
            draw_lines(d, &face, text, x0, x1 - x0, y0, y1 - y0, alignment, ACROSS, t.pad_x, vertical, t.pad_y);
        }
    }

    // The lines. A field with borders of its own draws them along its row in place of the table's rules.
    let mine = |i: usize, zone: BorderZone| t.column_borders.get(i).is_some_and(|b| b.overridden(zone));
    let own_line = |d: &mut Drawing, i: usize, pts: Vec<(f32, f32)>, zone: BorderZone| {
        let Some(b) = t.column_borders.get(i) else { return };
        let style = match zone {
            BorderZone::Heading => b.heading_style.as_deref(),
            BorderZone::Cells => b.cell_style.as_deref(),
            BorderZone::Boundary => b.heading_style.as_deref().or(b.cell_style.as_deref()),
        };
        draw_line(d, m, t, pts, false, style, b.pen, None, b.weight_mm, Pen::FINE);
    };
    // Down the fields at `at`: the rule over those without borders of their own, in as few lines as it takes.
    let upright = |d: &mut Drawing, at: f32, rule: Option<(&Rule, Pen, bool)>, zone: BorderZone| {
        let mut from = 0;
        for i in 0..=n {
            if i < n && !mine(i, zone) {
                continue;
            }
            if let (Some((rule, pen, on)), Some(y0), Some(y1)) = (rule, lines.get(from), lines.get(i))
                && from < i
            {
                draw_rule(d, m, t, rule, pen, on, vec![(at, *y0), (at, *y1)], false);
            }
            if let Some((y0, y1)) = down(i).filter(|_| i < n) {
                own_line(d, i, vec![(at, y0), (at, y1)], zone);
            }
            from = i + 1;
        }
    };
    upright(d, if left { body } else { body + across }, Some((&t.rules.header, Pen::MEDIUM, true)), BorderZone::Boundary);
    for (j, at) in cols.iter().enumerate().take(t.rows.len()).skip(1) {
        let (rule, pen) = if kind(t, j) == Reading::Totals { (&t.rules.totals, Pen::MEDIUM) } else { (&t.rules.rows, Pen::FINE) };
        upright(d, *at, Some((rule, pen, true)), BorderZone::Cells);
    }
    // Between two fields, and over the first and under the last where they have borders of their own. A group's header has none
    // through it, nor has a heading over both.
    let mut cells: Vec<(f32, f32)> = Vec::new();
    let mut from = body;
    for j in (0..t.rows.len()).filter(|j| header(*j)) {
        let Some((x0, x1)) = col(j) else { continue };
        if x0 > from + 0.01 {
            cells.push((from, x0));
        }
        from = x1;
    }
    if body + across > from + 0.01 {
        cells.push((from, body + across));
    }
    for (k, at) in lines.iter().enumerate().filter(|_| n > 0) {
        for zone in [BorderZone::Heading, BorderZone::Cells] {
            let owner = [Some(k).filter(|k| *k < n), k.checked_sub(1)].into_iter().flatten().find(|i| mine(*i, zone));
            let pieces = match zone {
                BorderZone::Cells => cells.clone(),
                _ => {
                    let joined = t.over.iter().any(|(from, to, _)| *from < k && k < *to);
                    vec![aside(if joined { t.over_h } else { 0.0 }, t.head)]
                }
            };
            for (x0, x1) in pieces {
                let pts = vec![(x0, *at), (x1, *at)];
                match owner {
                    Some(i) => own_line(d, i, pts, zone),
                    None if k > 0 && k < n => draw_rule(d, m, t, &t.rules.columns, Pen::FINE, true, pts, false),
                    None => {}
                }
            }
        }
    }
    for (j, row) in t.looks.iter().enumerate() {
        for (i, border) in row.iter().enumerate().filter_map(|(i, l)| Some((i, l.border.as_deref()?))) {
            let (Some((a, b)), Some((up, low))) = (col(j), down(i)) else { continue };
            draw_line(d, m, t, vec![(a, up), (b, up), (b, low), (a, low)], true, Some(border), None, None, None, Pen::FINE);
        }
    }
    // The frame: its top is the title's bottom line while it has a title.
    let base = t.rules.frame.shown(true);
    let titled = t.title_visible || !t.lines.is_empty();
    let sides = &t.rules.frame_edges;
    let frame = Rule { visible: Some(true), ..t.rules.frame.clone() };
    let heavy = |on: bool| on.then_some((&frame, Pen::HEAVY, true));
    let (outer, inner) = if left { (BorderZone::Heading, BorderZone::Cells) } else { (BorderZone::Cells, BorderZone::Heading) };
    upright(d, x, heavy(sides.left_shown(base)), outer);
    upright(d, x + w, heavy(sides.right_shown(base)), inner);
    let owned = |i: Option<usize>| i.is_some_and(|i| mine(i, BorderZone::Heading) || mine(i, BorderZone::Cells));
    if !titled && base && !owned(Some(0)) {
        draw_rule(d, m, t, &frame, Pen::HEAVY, true, vec![(x, top), (x + w, top)], false);
    }
    if sides.bottom_shown(base) && !owned(n.checked_sub(1)) {
        draw_rule(d, m, t, &frame, Pen::HEAVY, true, vec![(x, y + h), (x + w, y + h)], false);
    }
    if !titled {
        return;
    }
    // The title's block: a table of nothing else, as wide as this one.
    let mut rules = t.rules.clone();
    (rules.frame, rules.frame_edges) = (Rule { visible: Some(false), ..Rule::default() }, FrameEdges::default());
    let title = Table {
        side: Side::Top,
        headings: Vec::new(),
        rows: Vec::new(),
        kinds: Vec::new(),
        photos: Default::default(),
        looks: Vec::new(),
        widths: vec![w],
        row_heights: Vec::new(),
        head: 0.0,
        over: Vec::new(),
        column_borders: vec![ColumnBorders::default()],
        rules,
        ..t.clone()
    };
    draw_table(d, m, &title, (x, y));
}
