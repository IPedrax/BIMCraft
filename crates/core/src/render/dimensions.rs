//! Dimensions in a plan, each as its type says (`crate::dims`): its lines and witness lines in its pens and colour, its
//! ticks (diagonal, arrows, dots), its string (continuous, baseline or ordinate), and its numbers lettered in its font,
//! over the paper where its background is opaque, with the dimension's own text above and below them. Sizes are mm on
//! paper, so a dimension reads the same at any scale.

use super::*;
use crate::dims::{Background, DimString, DimensionType, Read, Tick, Witness};
use crate::model::{Line, Reference};

/// A dimension, of its kind.
pub(super) fn dimension(d: &mut Drawing, m: &Model, dim: &Dimension) {
    // Align's lock is shown by a front end, never drawn.
    if dim.alignment {
        return;
    }
    let t = m.dimension_type(dim);
    let ink = Ink { mm: f64::from(d.k) / d.view.scale * sheet::DENSITY, color: Rgb(t.color[0], t.color[1], t.color[2]), t };
    match dim.kind {
        DimKind::Aligned | DimKind::Linear => aligned(d, m, dim, &ink),
        DimKind::Angular => angular(d, m, dim, &ink),
        DimKind::Radial => radial(d, m, dim, &ink, false),
        DimKind::Diameter => radial(d, m, dim, &ink, true),
        DimKind::ArcLength => arc_length(d, m, dim, &ink),
    }
}

/// What a dimension draws with: its type, its colour, and how many model mm a mm of paper is in this view.
struct Ink {
    t: DimensionType,
    color: Rgb,
    mm: f64,
}

impl Ink {
    fn line(&self, d: &mut Drawing, pts: &[P2]) {
        d.line(pts, self.t.line_pen, self.color, false);
    }

    /// Where a witness line along `u` meets the dimension line at `p`, the mark there: a diagonal stroke across, or an
    /// arrowhead pointing at `p` along each of `toward` (the way the dimension line comes to it, from each side it does).
    fn tick(&self, d: &mut Drawing, p: P2, u: P2, toward: &[P2]) {
        let size = self.t.tick_size * self.mm;
        match self.t.tick {
            Tick::None => {}
            Tick::Diagonal => {
                let Some(&along) = toward.first() else { return };
                let k = (u + along).unit() * (size / 2.0);
                d.line(&[p - k, p + k], self.t.tick_pen, self.color, false);
            }
            Tick::Dot => {
                let r = size / 4.0;
                let ring: Vec<P2> = (0..16).map(|i| p + P2((f64::from(i) * PI / 8.0).cos(), (f64::from(i) * PI / 8.0).sin()) * r).collect();
                d.fill(&[ring], self.color);
            }
            Tick::Arrow | Tick::OpenArrow => {
                for &dir in toward {
                    // 15° either side of the line.
                    let (back, wide) = (p - dir * size, dir.perp() * (size * 0.268));
                    if self.t.tick == Tick::Arrow {
                        d.fill(&[vec![p, back + wide, back - wide]], self.color);
                    } else {
                        d.line(&[back + wide, p, back - wide], self.t.tick_pen, self.color, false);
                    }
                }
            }
        }
    }

    /// A witness line along `u` from what it measures, which spans `ta` to `tb` along `u` from the dimension line's point
    /// `c`, to the dimension line and past it; across it when what it measures crosses the dimension line. `own` is its own
    /// gap from what it measures, model mm, else the type's.
    fn witness(&self, d: &mut Drawing, c: P2, u: P2, (ta, tb): (f64, f64), own: Option<f64>) {
        let ext = self.t.witness_extension * self.mm;
        // Its own gap may reach as far as the dimension line, no farther.
        let gap = match own {
            Some(own) => own.min(ta.abs().min(tb.abs())),
            None => self.t.witness_gap * self.mm,
        };
        let (lo, hi) = (ta.min(tb), ta.max(tb));
        let (from, to) = match (lo > 0.0, hi < 0.0, self.t.witness) {
            (false, false, _) => (-ext, ext),
            (true, _, Witness::GapToElement) => (lo - gap, -ext),
            (_, true, Witness::GapToElement) => (hi + gap, ext),
            (true, _, Witness::Fixed) => (self.t.witness_length * self.mm - ext, -ext),
            (_, true, Witness::Fixed) => (ext - self.t.witness_length * self.mm, ext),
        };
        if (to - from).abs() > 1e-9 {
            self.line(d, &[c + u * from, c + u * to]);
        }
    }

    /// `text` centred on `at`, its lines running along `along`, a model direction; over the paper when the type's
    /// background is opaque.
    fn letter(&self, d: &mut Drawing, text: &str, at: P2, along: P2) {
        if text.is_empty() {
            return;
        }
        let tt = self.t.lettering();
        let layout = crate::text::layout(&tt, text, &crate::text::styles(&tt, text, false, &[]));
        // Clockwise on screen, y down.
        // As it runs on screen; never right to left, upside down, which a turned view would make of some.
        let (mut x, mut y) = d.view.along(along);
        if x < -1e-9 * x.abs().max(y.abs()).max(1.0) && d.view.angle != 0.0 {
            (x, y) = (-x, -y);
        }
        let angle = y.atan2(x) as f32;
        let k = d.px(sheet::DENSITY as f32);
        let [l, top, r, b] = layout.frame(0.0);
        let centre = ((l + r) / 2.0, (top + b) / 2.0);
        let origin = NoteFrame { at: (0.0, 0.0), k, angle }.px(centre);
        let c = d.view.px(at);
        let frame = NoteFrame { at: (c.0 - origin.0, c.1 - origin.1), k, angle };
        if self.t.background == Background::Opaque {
            let pad = 0.3;
            let ring: Vec<P2> = [(l - pad, top - pad), (r + pad, top - pad), (r + pad, b + pad), (l - pad, b + pad)]
                .into_iter()
                .map(|p| d.view.mm(frame.px(p)))
                .collect();
            d.fill(&[ring], PAPER);
        }
        let f = |(x, y): (f32, f32)| frame.px((f64::from(x), f64::from(y)));
        let part = std::mem::replace(&mut d.part, Part::Text);
        let drawn = layout.drawn();
        for letter in &drawn.fill {
            d.push(Prim::Fill { rings: letter.iter().map(|r| r.iter().copied().map(f).collect()).collect(), color: self.color });
        }
        for (pts, width) in drawn.strokes {
            d.push(Prim::Line {
                pts: pts.into_iter().map(f).collect(),
                width: (width * k).max(1.0),
                color: self.color,
                dash: None,
                closed: false,
            });
        }
        for (a, b) in drawn.underlines {
            let width = (drawn.underline_width * k).max(1.0);
            d.push(Prim::Line { pts: vec![frame.px(a), frame.px(b)], width, color: self.color, dash: None, closed: false });
        }
        d.part = part;
    }

    /// A number `spot`'s place, with the dimension's text above and below it and a leader line from its segment's centre
    /// when it stands far from it.
    fn draw_spot(&self, d: &mut Drawing, (above, below): &(String, String), label: &str, spot: &Spot) {
        if spot.leader {
            self.leader(d, (above, below), spot);
        }
        self.letter(d, label, spot.at, spot.along);
        self.letter(d, above, spot.above, spot.along);
        self.letter(d, below, spot.below, spot.along);
    }

    /// A leader line from `spot.anchor` toward the number, as far as the edge of the box it stands in with the text above and
    /// below it; none from inside that box.
    fn leader(&self, d: &mut Drawing, (above, below): (&str, &str), spot: &Spot) {
        let half = spot.height / 2.0;
        // How far up from the number a line of text stands; an empty one takes no room.
        let row = |text: &str, at: P2| if text.is_empty() { 0.0 } else { (at - spot.at).dot(spot.up) };
        let (over, under) = (row(above, spot.above), row(below, spot.below));
        let (top, bottom) = (over.max(under).max(0.0) + half, half - over.min(under).min(0.0));
        let dir = spot.anchor - spot.at;
        let (across, up) = (dir.dot(spot.along).abs(), dir.dot(spot.up));
        // How much of the way to the anchor the box reaches, past each of its edges.
        let share = |edge: f64, way: f64| if way > 1e-9 { edge / way } else { f64::INFINITY };
        let t = share(spot.width / 2.0, across).min(share(top, up)).min(share(bottom, -up));
        if t < 1.0 {
            self.line(d, &[spot.anchor, spot.at + dir * t]);
        }
    }
}

/// A dimension's number as laid out in its view's plane, model mm: where its centre is drawn, where its leader starts
/// (its segment's centre on the dimension line), the centre its manual offset is measured from, its size, and whether
/// it draws a leader line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DimensionLabel {
    pub at: P2,
    pub anchor: P2,
    pub base: P2,
    pub size: [f64; 2],
    pub leader: bool,
    /// The direction it reads in, a unit vector.
    pub along: P2,
}

/// What a dimension's number being dragged is drawn to, found once as the drag begins, so moving the pointer walks no model.
/// Its rows and columns are places along [`up`](Self::up) and [`along`](Self::along) from its natural place, each with the
/// point its guide starts at: its own first, then those of the numbers that were moved in the same view.
#[derive(Clone, Debug, PartialEq)]
pub struct TextSnaps {
    /// The place its offset is measured from, and where the dimension lays the number itself, as an offset from there.
    base: P2,
    normal: P2,
    along: P2,
    up: P2,
    rows: Vec<(f64, P2)>,
    columns: Vec<(f64, P2)>,
    /// How far off a moved number may be and still lend its row or column, model mm.
    near: f64,
}

/// Where a dragged number lands: its offset, whether that is where the dimension lays it itself, and the guides that hold it, each
/// from its source in a direction.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextSnap {
    pub offset: P2,
    pub normal: bool,
    pub guides: [Option<(P2, P2)>; 2],
}

/// How far off a moved number still lends its row or column, millimetres on paper.
const TEXT_SNAP_NEAR: f64 = 100.0;

impl TextSnaps {
    /// What number `segment` of dimension `id` is drawn to in the view `key` that shows it.
    pub fn of(m: &Model, id: Id, segment: usize, key: Id, ceiling: bool) -> Option<Self> {
        let Some(Element::Dimension(d)) = m.elements.get(id) else { return None };
        let spots = |d: &Dimension| label_spots(m, d, &m.dimension_type(d), crate::graphics::scale_of(m, d.view.unwrap_or(d.level)));
        let own = *spots(d).get(segment)?;
        let mut snaps = Self {
            base: own.base,
            normal: own.auto - own.base,
            along: own.along,
            up: own.up,
            rows: vec![(0.0, own.base)],
            columns: vec![(0.0, own.anchor)],
            near: TEXT_SNAP_NEAR * crate::graphics::scale_of(m, d.view.unwrap_or(d.level)),
        };
        for other in m.lookup().dimensions() {
            let Some(e @ Element::Dimension(o)) = m.elements.get(other) else { continue };
            if o.alignment || !o.texts.iter().any(|t| t.offset.is_some()) || !m.annotation_in(e, key, ceiling) {
                continue;
            }
            for (i, s) in spots(o).into_iter().enumerate() {
                if (other, i) == (id, segment) || o.text_offset(i).is_none() || s.along.dot(own.up).abs() > 1e-3 {
                    continue;
                }
                snaps.rows.push(((s.at - own.base).dot(own.up), s.at));
                snaps.columns.push(((s.at - own.base).dot(own.along), s.at));
            }
        }
        Some(snaps)
    }

    /// Where the number goes when it is dragged to `offset`, held by what is within `reach` of it, model mm.
    pub fn at(&self, offset: P2, reach: f64) -> TextSnap {
        let at = self.base + offset;
        let nearest = |lines: &[(f64, P2)], to: f64| {
            let mut best: Option<(f64, f64, P2)> = None;
            for &(s, from) in lines {
                let off = (s - to).abs();
                if off <= reach && at.dist(from) <= self.near && best.is_none_or(|b| off < b.0 - 1e-6) {
                    best = Some((off, s, from));
                }
            }
            best
        };
        let normal = offset.dist(self.normal) <= reach;
        let offset = if normal { self.normal } else { offset };
        let (x, y) = (offset.dot(self.along), offset.dot(self.up));
        let (column, row) = if normal {
            let own = |lines: &[(f64, P2)], to: f64| lines.first().filter(|l| (l.0 - to).abs() < 1e-6).map(|l| (0.0, l.0, l.1));
            (own(&self.columns, x), own(&self.rows, y))
        } else {
            (nearest(&self.columns, x), nearest(&self.rows, y))
        };
        TextSnap {
            offset: self.along * column.map_or(x, |c| c.1) + self.up * row.map_or(y, |r| r.1),
            normal,
            guides: [column.map(|c| (c.2, self.up)), row.map(|r| (r.2, self.along))],
        }
    }
}

/// One number's place, with its lettering's places above and below and the directions it runs along and stands up.
#[derive(Clone, Copy, Debug)]
struct Spot {
    at: P2,
    above: P2,
    below: P2,
    anchor: P2,
    base: P2,
    /// Where the dimension lays it itself.
    auto: P2,
    along: P2,
    up: P2,
    width: f64,
    height: f64,
    leader: bool,
}

/// `text`'s width, model mm, in the type's lettering.
fn label_width(t: &DimensionType, text: &str, mm: f64) -> f64 {
    if text.is_empty() {
        return 0.0;
    }
    let tt = t.lettering();
    let layout = crate::text::layout(&tt, text, &crate::text::styles(&tt, text, false, &[]));
    layout.width * mm
}

/// The width, model mm, of the widest of a number, what goes above it and what goes below it.
fn widest(t: &DimensionType, label: &str, above: &str, below: &str, mm: f64) -> f64 {
    label_width(t, label, mm).max(label_width(t, above, mm)).max(label_width(t, below, mm))
}

/// The distance from a segment's centre at which its number draws a leader, model mm.
fn leader_distance(t: &DimensionType, mm: f64) -> f64 {
    (t.text_offset + t.text_size * 1.5) * mm
}

/// The direction a number runs on screen, as `letter` reads it: a line running up the page reads from its foot, or with
/// up then right from its head.
fn reading_along(t: &DimensionType, along: P2) -> P2 {
    if t.read == Read::UpThenRight && along.1.abs() > along.0.abs() { along * -1.0 } else { along }
}

/// The value and its lower text either straddle a dimension line or sit together beside it.
enum Rows {
    /// The segment's centre and the point on the line used for automatic placement (possibly outside the segment).
    Across { anchor: P2, auto: P2 },
    /// Radial labels and three-line stair labels already have a centre beyond the line.
    Beside { anchor: P2, centre: P2 },
}

#[allow(clippy::too_many_arguments)]
fn spot(
    t: &DimensionType,
    mm: f64,
    label: &str,
    above: &str,
    below: &str,
    rows: Rows,
    along: P2,
    up: P2,
    manual: Option<[f64; 2]>,
) -> Spot {
    let size = t.text_size * mm;
    let off = t.text_offset * mm;
    let (anchor, natural, auto_center, row_step) = match rows {
        Rows::Across { anchor, auto } => {
            // Leave the type's offset on each side of the line, measured normal to it in paper units.
            let rise = off + size / 2.0;
            (anchor, anchor + up * rise, auto + up * rise, 2.0 * rise)
        }
        Rows::Beside { anchor, centre } => (anchor, centre, centre, off + size),
    };
    let at = match manual {
        Some([x, y]) => natural + P2(x, y),
        None => auto_center,
    };
    let width = widest(t, label, above, below, mm);
    Spot {
        at,
        above: at + up * (size * 1.5),
        below: at - up * row_step,
        anchor,
        base: natural,
        auto: auto_center,
        along: reading_along(t, along),
        up,
        width,
        height: size,
        leader: (at - anchor).length() > leader_distance(t, mm),
    }
}

/// How a number is laid out by its segment: as ever, over the middle of the dimension line; or, a stair's steps too long for
/// that, three lines stacked past the line, along it or, on an upright one, level.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Stack {
    No,
    Along,
    Level,
}

/// An aligned or a linear dimension's number, with what goes above and below it.
struct Number {
    label: String,
    extra: (String, String),
    stack: Stack,
}

/// An aligned or a linear dimension's numbers. A stair's steps too long for their segment on one line (`12 risers at
/// 6 7/8" = 6' 10 1/2"`) stand on two, the count over the length, and still too long, on three ([`Stack`]), so they need not
/// leave it: a stair's flights are dimensioned one after another, with no room past the ends. Where the length doesn't fit
/// along the line even so, the count and the size stand without it.
fn numbers(m: &Model, d: &Dimension, t: &DimensionType, mm: f64) -> Vec<Number> {
    let (n, cross) = m.crossings(d);
    let heights = n.1.abs() > 1.0 - 1e-6 && d.view.is_some_and(|v| m.section_geometry(v).is_some());
    (m.dimension_labels(d).into_iter().enumerate())
        .map(|(i, label)| {
            let (above, below) = m.dimension_extra(d, i);
            let span = cross.get(i + 1).zip(cross.get(i)).map_or(f64::INFINITY, |(b, a)| b.0 - a.0);
            let wide = |text: &str| label_width(t, text, mm);
            let number = |label: &str, above: &str, below: &str, stack| Number {
                label: label.to_string(),
                extra: (above.to_string(), below.to_string()),
                stack,
            };
            let Some((steps, length)) = label.split_once(" = ").filter(|_| d.steps && above.is_empty() && wide(&label) > span) else {
                return number(&label, &above, &below, Stack::No);
            };
            let length = format!("= {length}");
            // The count's own two lines, where it breaks the narrowest.
            let halves = (steps.match_indices(' '))
                .filter_map(|(k, _)| Some((steps.get(..k)?, steps.get(k + 1..)?)))
                .map(|(a, b)| (wide(a).max(wide(b)), a, b))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            match halves {
                Some((half, a, b)) if below.is_empty() && wide(steps) > span => {
                    if heights && stack_height(t, mm) <= span {
                        number(b, a, &length, Stack::Level)
                    } else if half.max(wide(&length)) <= span {
                        number(b, a, &length, Stack::Along)
                    } else {
                        number(b, a, "", Stack::No)
                    }
                }
                _ => number(&length, steps, &below, Stack::No),
            }
        })
        .collect()
}

/// How high three lines of a type's numbers stand, model mm.
fn stack_height(t: &DimensionType, mm: f64) -> f64 {
    (t.text_size * 3.5 + t.text_offset) * mm
}

/// Every number of dimension `d`, in the order `Model::dimension_labels` gives them, as it is laid out at `mm` model
/// millimetres to a paper millimetre.
fn label_spots(m: &Model, d: &Dimension, t: &DimensionType, mm: f64) -> Vec<Spot> {
    let labels = m.dimension_labels(d);
    let size = t.text_size * mm;
    let off = t.text_offset * mm;
    let outside = d.auto_text_outside.unwrap_or(t.auto_text_outside);
    let mut out = Vec::new();
    match d.kind {
        DimKind::Aligned | DimKind::Linear => {
            let (n, cross) = m.crossings(d);
            if cross.is_empty() {
                return out;
            }
            let u = n.perp();
            let on = |s: f64, w: f64| d.at + n * s + u * w;
            let mean = cross.iter().map(|(s, (a, b))| ((*a + *b) * 0.5 - on(*s, 0.0)).dot(u)).sum::<f64>() / cross.len() as f64;
            let away = if mean > 0.0 { -1.0 } else { 1.0 };
            let spacing = t.baseline_spacing * mm * away;
            match t.string {
                DimString::Continuous => {
                    // Where the labels that do not fit stand past the two outer witness lines, each further out than the last.
                    let (mut left, mut right) = (0.0, 0.0);
                    let (first, last) = (cross.first().map_or(0.0, |c| c.0), cross.last().map_or(0.0, |c| c.0));
                    let gap = t.tick_size.max(1.0) * mm;
                    for (i, (pair, Number { label, extra: (above, below), stack })) in
                        cross.windows(2).zip(&numbers(m, d, t, mm)).enumerate()
                    {
                        let [(s0, _), (s1, _)] = pair else { continue };
                        let width = widest(t, label, above, below, mm);
                        let span = s1 - s0;
                        let mid = (s0 + s1) / 2.0;
                        if *stack != Stack::No {
                            // The middle line's centre, past the lowest line of the three.
                            let (along, up, out_by) = match stack {
                                Stack::Level => (P2(1.0, 0.0), P2(0.0, 1.0), off + width / 2.0),
                                _ => (n, u, 2.0 * off + size * 1.5),
                            };
                            let (anchor, centre) = (on(mid, 0.0), on(mid, 0.0) + u * out_by);
                            let manual = d.text_offset(i);
                            let mut placed = spot(t, mm, label, above, below, Rows::Beside { anchor, centre }, along, up, manual);
                            placed.leader = (placed.at - centre).length() > leader_distance(t, mm);
                            out.push(placed);
                            continue;
                        }
                        let s = if outside && width > span {
                            // The outer witness line nearest the segment: the right one on a tie, so a lone narrow number goes
                            // east (or north) of its witness line.
                            if (last - mid) <= (mid - first) {
                                let s = last + gap + right + width / 2.0;
                                right += width + gap;
                                s
                            } else {
                                let s = first - gap - left - width / 2.0;
                                left += width + gap;
                                s
                            }
                        } else {
                            mid
                        };
                        let rows = Rows::Across { anchor: on(mid, 0.0), auto: on(s, 0.0) };
                        out.push(spot(t, mm, label, above, below, rows, n, u, d.text_offset(i)));
                    }
                }
                DimString::Baseline => {
                    let lines: Vec<(f64, usize, usize)> = (1..cross.len()).map(|i| ((i - 1) as f64 * spacing, 0, i)).collect();
                    let gap = t.tick_size.max(1.0) * mm;
                    for (k, (&(w, i, j), label)) in lines.iter().zip(&labels).enumerate() {
                        let (Some(&(s0, _)), Some(&(s1, _))) = (cross.get(i), cross.get(j)) else { continue };
                        let prev = cross.get(j.saturating_sub(1)).map_or(s0, |c| c.0);
                        let (above, below) = m.dimension_extra(d, k);
                        let width = widest(t, label, &above, &below, mm);
                        let span = s1 - prev;
                        let mid = (prev + s1) / 2.0;
                        let s = if outside && width > span { s1 + gap + width / 2.0 } else { mid };
                        let rows = Rows::Across { anchor: on(mid, w), auto: on(s, w) };
                        out.push(spot(t, mm, label, &above, &below, rows, n, u, d.text_offset(k)));
                    }
                }
                DimString::Ordinate => {
                    for (i, (&(s, _), label)) in cross.iter().zip(&labels).enumerate() {
                        let (above, below) = m.dimension_extra(d, i);
                        let anchor = on(s, 0.0);
                        out.push(spot(t, mm, label, &above, &below, Rows::Across { anchor, auto: anchor }, n, u, d.text_offset(i)));
                    }
                }
            }
        }
        DimKind::Angular => {
            let Some((o, from, sweep)) = m.angle_sector(d) else { return out };
            let r = d.at.dist(o);
            if r <= 0.0 {
                return out;
            }
            let ray = |a: f64| P2(a.cos(), a.sin());
            let mid = ray(from + sweep / 2.0);
            let along = if mid.perp().0 < 0.0 { mid.perp() * -1.0 } else { mid.perp() };
            let up = if mid.dot(along.perp()) >= 0.0 { along.perp() } else { along.perp() * -1.0 };
            if let Some(label) = labels.first() {
                let (above, below) = m.dimension_extra(d, 0);
                let anchor = o + mid * r;
                let rows = Rows::Across { anchor, auto: anchor };
                out.push(spot(t, mm, label, &above, &below, rows, along, up, d.text_offset(0)));
            }
        }
        DimKind::Radial | DimKind::Diameter => {
            let Some(Ok((c, r))) = d.refs.first().map(|x| m.reference_arc(x)) else { return out };
            let u = if d.at.dist(c) > 0.0 { (d.at - c).unit() } else { P2(1.0, 0.0) };
            let end = if d.at.dist(c) > r { d.at } else { c + u * r };
            let along = if u.0 < -1e-9 { u * -1.0 } else { u };
            let up = along.perp();
            if let Some(label) = labels.first() {
                let (above, below) = m.dimension_extra(d, 0);
                let wide = label_width(t, label, mm);
                let centre = end + u * (wide / 2.0 + off);
                let rows = Rows::Beside { anchor: centre, centre };
                out.push(spot(t, mm, label, &above, &below, rows, along, up, d.text_offset(0)));
            }
        }
        DimKind::ArcLength => {
            let Ok((o, _radius, from, sweep)) = m.arc_span(d) else { return out };
            let r = d.at.dist(o);
            if r <= 0.0 {
                return out;
            }
            let ray = |a: f64| P2(a.cos(), a.sin());
            let mid = ray(from + sweep / 2.0);
            let along = if mid.perp().0 < 0.0 { mid.perp() * -1.0 } else { mid.perp() };
            let up = if mid.dot(along.perp()) >= 0.0 { along.perp() } else { along.perp() * -1.0 };
            if let Some(label) = labels.first() {
                let (above, below) = m.dimension_extra(d, 0);
                let anchor = o + mid * r;
                let rows = Rows::Across { anchor, auto: anchor };
                out.push(spot(t, mm, label, &above, &below, rows, along, up, d.text_offset(0)));
            }
        }
    }
    out
}

/// Where dimension `d`'s numbers stand in its view's plane, model mm, as [`render`](crate::render) lays them out.
pub(crate) fn label_places(m: &Model, d: &Dimension) -> Vec<DimensionLabel> {
    let t = m.dimension_type(d);
    let mm = crate::graphics::scale_of(m, d.view.unwrap_or(d.level));
    label_spots(m, d, &t, mm)
        .into_iter()
        .map(|s| DimensionLabel { at: s.at, anchor: s.anchor, base: s.base, size: [s.width, s.height], leader: s.leader, along: s.along })
        .collect()
}

/// The distance from a segment's centre at which its number draws a leader, model mm.
pub(crate) fn leader_distance_for(m: &Model, d: &Dimension) -> f64 {
    let t = m.dimension_type(d);
    let mm = crate::graphics::scale_of(m, d.view.unwrap_or(d.level));
    leader_distance(&t, mm)
}

/// An aligned or linear dimension: its line through `at` (a baseline string's lines stacked out from it), a witness line
/// from each reference, ticks where they meet, and the numbers.
fn aligned(d: &mut Drawing, m: &Model, dim: &Dimension, ink: &Ink) {
    let (n, stations) = m.stations(dim);
    if stations.is_empty() {
        return;
    }
    let cross: Vec<(f64, Line)> = stations.iter().map(|(s, l, _)| (*s, *l)).collect();
    // Along the references, the side the text goes; a baseline string's lines step away from what it measures.
    let u = n.perp();
    let on = |s: f64, w: f64| dim.at + n * s + u * w;
    let mean = cross.iter().map(|(s, (a, b))| ((*a + *b) * 0.5 - on(*s, 0.0)).dot(u)).sum::<f64>() / cross.len() as f64;
    let away = if mean > 0.0 { -1.0 } else { 1.0 };
    let ext = ink.t.line_extension * ink.mm;
    let spacing = ink.t.baseline_spacing * ink.mm * away;
    // Each line: how far out it is, and the crossings it runs between.
    let lines: Vec<(f64, usize, usize)> = match ink.t.string {
        DimString::Baseline => (1..cross.len()).map(|i| ((i - 1) as f64 * spacing, 0, i)).collect(),
        DimString::Continuous | DimString::Ordinate => vec![(0.0, 0, cross.len() - 1)],
    };
    for &(w, i, j) in &lines {
        let (Some(&(s0, _)), Some(&(s1, _))) = (cross.get(i), cross.get(j)) else { continue };
        ink.line(d, &[on(s0, w) - n * ext, on(s1, w) + n * ext]);
    }
    for (k, &(s, (a, b))) in cross.iter().enumerate() {
        // The farthest line it reaches: a baseline's first reference all of them, each other its own.
        let w = match ink.t.string {
            DimString::Baseline if k == 0 => lines.last().map_or(0.0, |l| l.0),
            DimString::Baseline => lines.get(k.saturating_sub(1)).map_or(0.0, |l| l.0),
            _ => 0.0,
        };
        let c = on(s, w);
        let of = stations.get(k).map(|(_, _, r)| r);
        let (a, b) = of.and_then(|r| grid_drawn(d, m, dim, r, c)).unwrap_or((a, b));
        ink.witness(d, c, u, ((a - c).dot(u), (b - c).dot(u)), of.and_then(|r| dim.gap(r)));
        for &(lw, i, j) in &lines {
            if k < i || k > j {
                continue;
            }
            // A slash follows the dimension axis, even at the first witness. Only arrows need the approach
            // from each segment, or two adjacent dimensions would draw an X at their common witness.
            let toward: &[P2] = match (ink.t.tick, k == i, k == j) {
                (Tick::Diagonal, ..) => &[n],
                (_, true, true) => &[n * -1.0, n],
                (_, true, false) => &[n * -1.0],
                (_, false, true) => &[n],
                (_, false, false) => &[n, n * -1.0],
            };
            ink.tick(d, on(s, lw), u, toward);
        }
    }
    let spots = label_spots(m, dim, &ink.t, ink.mm);
    for (number, spot) in numbers(m, dim, &ink.t, ink.mm).iter().zip(&spots) {
        ink.draw_spot(d, &number.extra, &number.label, spot);
    }
}

/// The line through point `c` of dimension `dim` of the grid `r` is of, as tall as section or elevation drawing `d` has it,
/// where the view itself doesn't say ([`crate::drawing_plane::grid_stands_in`]); past the levels in a sketch, which finds no
/// heights. None of anything else.
fn grid_drawn(d: &Drawing, m: &Model, dim: &Dimension, r: &Reference, c: P2) -> Option<Line> {
    let view = dim.view.filter(|v| m.vertical_view(*v))?;
    let Some(Element::Grid(g)) = m.elements.get(r.id) else { return None };
    if crate::drawing_plane::grid_stands_in(m, view, g).is_some() {
        return None;
    }
    let levels = || m.levels().iter().fold((0.0, 0.0), |(lo, hi): (f64, f64), (_, l)| (lo.min(l.elevation), hi.max(l.elevation)));
    let (lo, hi) = crate::drawing_plane::grid_stands(m, g, d.heights.unwrap_or_else(levels));
    Some((P2(c.0, lo), P2(c.0, hi)))
}

/// A witness line of an aligned or linear dimension, as its grips take it.
#[derive(Clone, Copy, Debug)]
pub struct WitnessLine {
    pub of: Reference,
    /// Where it meets the dimension line.
    pub tick: P2,
    /// Where it starts, its gap off what it measures. None where it has no such end: across the dimension line, or as long
    /// as its type fixes it.
    pub end: Option<P2>,
    /// What it measures, across from the tick, and the way from there to the dimension line.
    foot: P2,
    toward: P2,
}

impl WitnessLine {
    /// The gap that starts it level with `p`, model mm: from nothing to all the way to the dimension line.
    pub fn gap_to(&self, p: P2) -> f64 {
        (p - self.foot).dot(self.toward).clamp(0.0, self.tick.dist(self.foot))
    }
}

/// The witness lines of `dim`, an aligned or a linear one, as its view draws them.
pub fn witness_lines(m: &Model, dim: &Dimension) -> Vec<WitnessLine> {
    if !matches!(dim.kind, DimKind::Aligned | DimKind::Linear) {
        return Vec::new();
    }
    let mm = scale_of(m, dim.view.unwrap_or(dim.level));
    let t = m.dimension_type(dim);
    let (n, stations) = m.stations(dim);
    let u = n.perp();
    stations
        .into_iter()
        .map(|(s, (a, b), of)| {
            let tick = dim.at + n * s;
            let (ta, tb) = ((a - tick).dot(u), (b - tick).dot(u));
            let off = if ta.min(tb) > 0.0 {
                ta.min(tb)
            } else if ta.max(tb) < 0.0 {
                ta.max(tb)
            } else {
                0.0
            };
            let foot = tick + u * off;
            let toward = u * if off > 0.0 { -1.0 } else { 1.0 };
            let gap = dim.gap(&of).unwrap_or(t.witness_gap * mm).min(off.abs());
            let end = (off != 0.0 && t.witness == Witness::GapToElement).then(|| foot + toward * gap);
            WitnessLine { of, tick, end, foot, toward }
        })
        .collect()
}

/// An angular dimension: an arc through `at` between its two lines, witness lines out along them to it, ticks at its
/// ends, and the angle outside its middle.
fn angular(d: &mut Drawing, m: &Model, dim: &Dimension, ink: &Ink) {
    let Some((o, from, sweep)) = m.angle_sector(dim) else { return };
    let r = dim.at.dist(o);
    if r <= 0.0 {
        return;
    }
    let ray = |t: f64| P2(t.cos(), t.sin());
    let arc: Vec<P2> = (0..=48).map(|i| o + ray(from + sweep * f64::from(i) / 48.0) * r).collect();
    ink.line(d, &arc);
    let lines: Vec<(P2, P2)> = dim.refs.iter().filter_map(|x| m.reference_line(x).ok()).collect();
    for (t, toward) in [(from, -1.0), (from + sweep, 1.0)] {
        let u = ray(t);
        // How far out along this ray its line reaches: the witness line runs from there to the arc.
        let reach = lines
            .iter()
            .filter(|(a, b)| geom::parallel(*a, *b, o, o + u))
            .flat_map(|(a, b)| [(*a - o).dot(u), (*b - o).dot(u)])
            .fold(0.0, f64::max);
        ink.witness(d, o + u * r, u, (-r, reach - r), None);
        ink.tick(d, o + u * r, u, &[u.perp() * toward]);
    }
    for (i, (label, spot)) in m.dimension_labels(dim).iter().zip(&label_spots(m, dim, &ink.t, ink.mm)).enumerate() {
        ink.draw_spot(d, &m.dimension_extra(dim, i), label, spot);
    }
}

/// A radial or a diameter dimension: a line from a round element's centre toward `at` (a diameter's from the edge
/// opposite, through the centre), its ticks where it meets the edge, a cross at the centre, and the number past its end.
fn radial(d: &mut Drawing, m: &Model, dim: &Dimension, ink: &Ink, across: bool) {
    let Some(Ok((c, r))) = dim.refs.first().map(|x| m.reference_arc(x)) else { return };
    let u = if dim.at.dist(c) > 0.0 { (dim.at - c).unit() } else { P2(1.0, 0.0) };
    let (edge, end) = (c + u * r, if dim.at.dist(c) > r { dim.at } else { c + u * r });
    let start = if across { c - u * r } else { c };
    ink.line(d, &[start, end]);
    // Inside a circle too small for it, the arrow comes in from outside.
    let small = r < 2.0 * ink.t.tick_size * ink.mm && end != edge;
    ink.tick(d, edge, u.perp(), &[if small { u * -1.0 } else { u }]);
    if across {
        ink.tick(d, c - u * r, u.perp(), &[u * -1.0]);
    }
    if ink.t.centre_mark {
        let arm = 0.8 * ink.mm;
        for k in [P2(arm, 0.0), P2(0.0, arm)] {
            ink.line(d, &[c - k, c + k]);
        }
    }
    for (i, (label, spot)) in m.dimension_labels(dim).iter().zip(&label_spots(m, dim, &ink.t, ink.mm)).enumerate() {
        ink.draw_spot(d, &m.dimension_extra(dim, i), label, spot);
    }
}

/// An arc length dimension: an arc through `at` round the arc's centre, as far round as it sweeps, witness lines out
/// along the radii from its ends, ticks where they cross, and its length outside its middle.
fn arc_length(d: &mut Drawing, m: &Model, dim: &Dimension, ink: &Ink) {
    let Ok((o, radius, from, sweep)) = m.arc_span(dim) else { return };
    let r = dim.at.dist(o);
    if r <= 0.0 {
        return;
    }
    let ray = |t: f64| P2(t.cos(), t.sin());
    let n = ((sweep.abs() / 0.05).ceil() as u32).clamp(8, 720);
    let line: Vec<P2> = (0..=n).map(|i| o + ray(from + sweep * f64::from(i) / f64::from(n)) * r).collect();
    ink.line(d, &line);
    let turn = sweep.signum();
    for (t, toward) in [(from, -turn), (from + sweep, turn)] {
        let u = ray(t);
        ink.witness(d, o + u * r, u, (radius - r, radius - r), None);
        ink.tick(d, o + u * r, u, &[u.perp() * toward]);
    }
    for (i, (label, spot)) in m.dimension_labels(dim).iter().zip(&label_spots(m, dim, &ink.t, ink.mm)).enumerate() {
        ink.draw_spot(d, &m.dimension_extra(dim, i), label, spot);
    }
}
