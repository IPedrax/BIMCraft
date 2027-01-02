//! Plan views: what a level's plan shows, as a display list of filled rings and polylines in
//! pixels, drawn to SVG or PNG. Drafting conventions: walls and columns the cut plane passes
//! through get a heavy outline and grey poché, and below it a thin one (faint past the view
//! range's bottom); doors a leaf and swing, windows glass lines, stairs their risers up to the cut
//! line and a walk line, roofs their ridge and hips (dashed overhead, below the view range's top),
//! rooms a tag, grids their type's line and a bubble at each end, dimensions witness lines and ticks
//! (an arc for an angle, an arrow for a radius), door and window tags their mark in a box, text
//! notes their lines, spot elevations a triangle and their height, sections their line and head,
//! elevations a marker, sloped floors their slope arrow, shafts their outline and a cross; all of
//! it inside the plan's crop region. A level's reflected ceiling plan cuts its walls higher, over
//! the doors, and looks up at its ceilings: their outlines and tiles. Sections and elevations draw the
//! same way along their line and up: the cut in poché, levels and grids, notes and spot
//! elevations, over the 3D view's hidden-line picture of what lies beyond.

use bimcraft_i18n::msg;
use std::borrow::Cow;

use std::collections::BTreeMap;
use std::f64::consts::PI;
use std::fmt::Write;

use tiny_skia::{Color, FillRule, IntSize, LineCap, LineJoin, Paint, PathBuilder, Pixmap, PixmapPaint, Stroke, StrokeDash, Transform};

use crate::component_geometry::{PlanShapes, index as component_index};
use crate::family::views::DisplayedForms;
use crate::fills::Placed;
use crate::geom::{self, P2};
use crate::graphics::{Detail, Look, scale_of};
use crate::level_heads::End;
use crate::model::{
    Annotation, CEILING_CUT, Ceiling, DetailLine, DimKind, Dimension, Element, FilledRegion, Floor, Function, Grid, Id, Key, Layer,
    LeaderKind, Material, Model, Note, Opening, Pattern, PlanRange, Railing, Ramp, Roof, Section, Shaft, Stair, TOL, Tag, TagOrientation,
    View3D, Wall,
};
use crate::model::{Guid, Viewport};
use crate::pen::{Pen, Weights};
use crate::styles::{BY_CATEGORY, BY_CATEGORY_OWN_COLOUR, ObjectStyle};
use crate::tag_types::{Lettering, Outside, Words};
use crate::texture::Sampler;
use crate::view_range::Zone;
use crate::view3d::{self, Camera, Clip, Image, Scene};
pub use crate::view3d::{FragmentStats, SectionCache};
use crate::walls::{self, Axis};
use crate::{font, massing, sheet, stairs, table};

mod again;
mod crop;
mod dimensions;
mod family_elevation;
pub(crate) use family_elevation::{ElevationCapture, family_elevation};
mod hidden;
mod joins;
pub mod lit;
pub(crate) mod pick;
use dimensions::dimension;
pub use dimensions::{DimensionLabel, TextSnap, TextSnaps, WitnessLine, witness_lines};

/// Where dimension `d`'s numbers stand in its view's plane, model mm: where each is drawn, its segment's centre for a
/// leader, the centre its manual offset is measured from, its size and whether it draws a leader line.
pub fn dimension_text_places(m: &Model, d: &Dimension) -> Vec<DimensionLabel> {
    dimensions::label_places(m, d)
}

/// The distance from a segment's centre at which its number draws a leader, model mm.
pub fn dimension_leader_distance(m: &Model, d: &Dimension) -> f64 {
    dimensions::leader_distance_for(m, d)
}
#[cfg(test)]
pub(crate) use joins::{joint_work, joint_work_reset};
mod regions;
pub(crate) mod revision_clouds;
mod section_again;
mod spots;
mod surfaces;
pub(crate) use surfaces::{material_of, surface_pattern};
mod under_roofs;

pub use revision_clouds::{clip_revision_region, element_cloud_overlay, revision_points_3d, visible_revision_regions};

pub use again::PlanKept;
pub use spots::leader_end;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    /// The grey as light as it.
    pub fn grey(self) -> Rgb {
        let l = (0.299 * f64::from(self.0) + 0.587 * f64::from(self.1) + 0.114 * f64::from(self.2)).round().clamp(0.0, 255.0) as u8;
        Rgb(l, l, l)
    }
}

pub const PAPER: Rgb = Rgb(255, 255, 255);
/// Wall poché, the grey of cut walls.
pub const POCHE: Rgb = Rgb(168, 168, 168);
/// A cut compound wall's layers that aren't its structure: lighter.
pub const LIGHT_POCHE: Rgb = Rgb(212, 212, 212);
pub(crate) const INK: Rgb = Rgb(25, 25, 25);
pub(crate) const FAINT: Rgb = Rgb(120, 120, 120);
/// How far apart a pattern's lines are in a [`Swatch`], px.
const SWATCH_GAP: f64 = 6.0;
/// A reference plane's line in plan.
pub(crate) const REFERENCE_PLANE: Rgb = Rgb(70, 140, 90);
/// A mass's outline, dashed.
const MASS: Rgb = Rgb(88, 112, 168);
/// A scope box's outline and name: a muted violet, apart from the model's ink and the reference planes' green.
pub(crate) const SCOPE_BOX: Rgb = Rgb(112, 80, 160);
/// A scope box's dash-dot, its on and off lengths on paper as an annotation line's.
const SCOPE_BOX_DASH: [f32; 4] = [12.0, 3.0, 2.0, 3.0];
/// Room for grid bubbles and the view title around the drawing, px.
const MARGIN: f64 = 70.0;
/// The size of the lettering of marks, bubbles and tags, px: the DTG's smallest label.
pub(crate) const LABEL: f32 = 11.0;
/// The radius of a door tag's corners, px.
const TAG_RADIUS: f32 = 4.0;

/// What a primitive draws of its element, for the view's overrides: lines and fills in projection
/// (what lies below the cut plane, beyond a section's line, annotation) or where the view cuts
/// it; lettering, which takes a line colour and no weight; and hatching, which takes neither.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Part {
    #[default]
    Projection,
    Cut,
    Text,
    Pattern,
    /// A surface pattern's solid fill a plan sees through, by its percent: the view's transparency for its element. Else as a
    /// [`Part::Pattern`].
    SeenThrough(u8),
    /// A ceiling's tiles: lines of the model like its outline, picked, snapped to and overridden as those are, and laid as a
    /// pattern is ([`Part::laid`]).
    Tiles,
    /// Stroke-like pattern graphics: filled dots and font outlines take line colour overrides.
    LinePattern,
    /// What a placed image or PDF draws, and the wall round a graphic schedule's opening: its fills by the non-zero rule (a letter's counters and a frame's opening stay open),
    /// and kept in their own colours when it is selected or hovered, which a front end shows over the whole of it.
    Picture,
    /// Annotation kept with an element when its revision is drawn.
    Revision,
}

impl Part {
    /// Whether this part's lines turn their corners mitred, square as a cut wall's corner: all but lettering, whose strokes
    /// turn round, so a V's point doesn't stick out.
    pub(crate) fn mitred(self) -> bool {
        self != Part::Text
    }

    /// Whether this is a surface's or a cut's hatching, a fill seen through included.
    pub fn is_pattern(self) -> bool {
        matches!(self, Part::Pattern | Part::SeenThrough(_))
    }

    /// How opaque its fills are, 0 to 255.
    pub fn alpha(self) -> u8 {
        match self {
            Part::SeenThrough(percent) => opacity(percent),
            _ => 255,
        }
    }

    /// Whether this part's lines are laid: Align, Move and Rotate on one move them all.
    pub fn laid(self) -> bool {
        matches!(self, Part::Pattern | Part::Tiles)
    }
}

/// How opaque what is seen through by `percent` is, 0 to 255.
fn opacity(percent: u8) -> u8 {
    (u16::from(100 - percent.min(100)) * 255 / 100) as u8
}

impl Drawing {
    /// How opaque primitive `i` is filled, 0 to 255 ([`Part::alpha`]).
    pub(crate) fn alpha(&self, i: usize) -> u8 {
        self.parts.get(i).map_or(255, |p| p.alpha())
    }
    /// Whether primitive `i`'s corners are mitred ([`Part::mitred`]).
    pub(crate) fn mitred(&self, i: usize) -> bool {
        self.parts.get(i).is_none_or(|p| p.mitred())
    }
    /// How primitive `i`'s open ends cap ([`crate::lines::LineCap`]).
    pub fn cap(&self, i: usize) -> crate::lines::LineCap {
        self.caps.get(i).copied().unwrap_or_default()
    }
}

/// The diamond cap polygons at the open ends of `pts` (width `width`), empty for closed paths, zero-width lines, or
/// degenerate paths. Each diamond spans `width` across the stroke and extends `width / 2` outward along the end tangent.
pub(crate) fn diamond_caps(pts: &[(f32, f32)], width: f32, closed: bool) -> Vec<[(f32, f32); 4]> {
    if closed || pts.len() < 2 || !width.is_finite() || width <= 0.0 {
        return Vec::new();
    }
    let r = width * 0.5;
    let mut out = Vec::with_capacity(2);
    let mut push_end = |end: (f32, f32), neighbor: (f32, f32)| {
        let (dx, dy) = (end.0 - neighbor.0, end.1 - neighbor.1);
        let len = dx.hypot(dy);
        if !len.is_finite() || len <= 1e-6 {
            return;
        }
        let (tx, ty) = (dx / len, dy / len);
        let (nx, ny) = (-ty, tx);
        out.push([
            (end.0 + nx * r, end.1 + ny * r),
            (end.0 + tx * r, end.1 + ty * r),
            (end.0 - nx * r, end.1 - ny * r),
            (end.0 - tx * r, end.1 - ty * r),
        ]);
    };
    if let Some(&first) = pts.first()
        && let Some(&next) = pts.iter().skip(1).find(|&&q| (q.0 - first.0).hypot(q.1 - first.1) > 1e-6)
    {
        push_end(first, next);
    }
    if let Some(&last) = pts.last()
        && let Some(&prev) = pts.iter().rev().skip(1).find(|&&q| (last.0 - q.0).hypot(last.1 - q.1) > 1e-6)
    {
        push_end(last, prev);
    }
    out
}

#[derive(Clone)]
pub enum Prim {
    /// Notes and title-block lettering: layout in paper mm, placement in pixels, and the exact paint it replaces.
    /// The fallback contains only fills and lines, already placed, in their original paint order.
    /// Cropping may leave only a subset of the layout; a text exporter must clip characters itself.
    /// After `Look::dress`, fallback fills take the override fill colour and lines take its color.
    Text {
        frame: NoteFrame,
        layout: std::sync::Arc<crate::text::Layout>,
        fallback: Vec<Prim>,
    },
    Fill {
        rings: Vec<Vec<(f32, f32)>>,
        color: Rgb,
    },
    Line {
        pts: Vec<(f32, f32)>,
        width: f32,
        color: Rgb,
        /// Its on and off lengths, px, again and again; none, solid.
        dash: Option<Vec<f32>>,
        closed: bool,
    },
    /// A picture, its top left corner `at`, a pixel to a pixel: a section's on a sheet. `ink` when all of it is one colour
    /// the view gives (a scan the view fills), not colours of its own: a dark canvas shows it as it is rather than dimmed.
    /// `angle` turns it about its own middle, radians on the drawing (y down; a positive angle looks clockwise).
    Image {
        at: (f32, f32),
        width: u32,
        height: u32,
        rgba: Vec<u8>,
        ink: bool,
        angle: f32,
        /// The project's picture it shows, for what draws finer than this drawing's pixels (a PDF, a window that zooms). A placed
        /// picture's `rgba` is empty, its pixels worked out only where they are asked for ([`Prim::pixels`]).
        full: Option<Full>,
    },
}

/// The picture an image shows, and the part of it: its left, top, right and bottom, 0 to 1 across and down the picture. The
/// left past the right is mirrored, and so the top past the bottom. What reaches past the picture shows nothing.
#[derive(Clone, Debug, PartialEq)]
pub struct Full {
    pub picture: crate::texture::Picture,
    pub part: [f64; 4],
    /// Whether it is shown in shades of grey, as a print without colour shows it.
    pub grey: bool,
    /// The ring it is cut to, 0 to 1 across and down the image before it is turned: a turned picture's at the edges of its view,
    /// which no part of it alone could follow. None where all of the image shows.
    pub cut: Option<Vec<(f64, f64)>>,
}

impl Full {
    /// All of `picture`.
    pub fn whole(picture: crate::texture::Picture) -> Full {
        Full { picture, part: [0.0, 0.0, 1.0, 1.0], grey: false, cut: None }
    }

    /// The part from `(x0, y0)` to `(x1, y1)`, 0 to 1 across and down what it shows now.
    pub(crate) fn within(self, (x0, y0): (f64, f64), (x1, y1): (f64, f64)) -> Full {
        let [l, t, r, b] = self.part;
        let (across, down) = (|x: f64| l + (r - l) * x, |y: f64| t + (b - t) * y);
        let part = [across(x0), down(y0), across(x1), down(y1)];
        let cut = self.cut.map(|ring| ring.into_iter().map(|(x, y)| ((x - x0) / (x1 - x0), (y - y0) / (y1 - y0))).collect());
        Full { part, cut, ..self }
    }

    /// The ring of the image where it shows its picture, clockwise from its top left, 0 to 1 across and down it; empty where it
    /// shows none.
    pub fn ring(&self) -> Vec<(f64, f64)> {
        let Some([x0, y0, x1, y1]) = self.there() else { return Vec::new() };
        match &self.cut {
            None => vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)],
            Some(ring) => {
                let ring: Vec<(f32, f32)> = ring.iter().map(|(x, y)| (*x as f32, *y as f32)).collect();
                let kept = clip_ring(&ring, (x0 as f32, y0 as f32), (x1 as f32, y1 as f32));
                kept.into_iter().map(|(x, y)| (f64::from(x), f64::from(y))).collect()
            }
        }
    }

    /// Of what it shows, how far across and down the picture itself starts and ends, 0 to 1; none where it shows none of it.
    pub fn there(&self) -> Option<[f64; 4]> {
        let [l, t, r, b] = self.part;
        let side = |from: f64, to: f64| {
            let (p, q) = ((0.0 - from) / (to - from), (1.0 - from) / (to - from));
            (p.min(q).max(0.0), p.max(q).min(1.0))
        };
        let ((x0, x1), (y0, y1)) = (side(l, r), side(t, b));
        (x0 < x1 && y0 < y1).then_some([x0, y0, x1, y1])
    }

    /// It in `w` by `h` px of straight RGBA, clear past what it is cut to: each the mean of the picture's pixels it covers, or the nearest where they are
    /// larger than it; clear past the picture.
    pub fn rgba(&self, w: u32, h: u32) -> Vec<u8> {
        let (pw, ph, rgb) = self.picture.pixels();
        let (w, h) = (w as usize, h as usize);
        let [l, t, r, b] = self.part;
        // For each pixel along a side, the picture's pixels it takes: none past its edge.
        let spans = |from: f64, to: f64, n: usize, of: usize| -> Vec<Option<(usize, usize)>> {
            let step = (to - from) / n.max(1) as f64;
            let one = |i: usize| {
                let mid = (from + (i as f64 + 0.5) * step) * of as f64;
                if !(mid >= 0.0 && mid < of as f64) {
                    return None;
                }
                let half = step.abs() * of as f64 / 2.0;
                if half <= 0.5 {
                    return Some((mid as usize, mid as usize + 1));
                }
                let first = ((mid - half).round().max(0.0) as usize).min(of - 1);
                Some((first, ((mid + half).round() as usize).clamp(first + 1, of)))
            };
            (0..n).map(one).collect()
        };
        let (across, down) = (spans(l, r, w, pw), spans(t, b, h, ph));
        let mut out = Vec::with_capacity(w * h * 4);
        for rows in &down {
            for columns in &across {
                let (Some((y0, y1)), Some((x0, x1))) = (*rows, *columns) else {
                    out.extend([0; 4]);
                    continue;
                };
                let (mut sum, mut n) = ([0_u64; 3], 0);
                for y in y0..y1 {
                    for p in rgb.get((y * pw + x0) * 3..(y * pw + x1) * 3).unwrap_or_default().as_chunks::<3>().0 {
                        sum.iter_mut().zip(p).for_each(|(s, c)| *s += u64::from(*c));
                        n += 1;
                    }
                }
                let [red, green, blue] = sum.map(|s| ((s + n / 2) / n.max(1)) as u8);
                let c = Rgb(red, green, blue);
                let Rgb(red, green, blue) = if self.grey { c.grey() } else { c };
                out.extend([red, green, blue, 255]);
            }
        }
        if let Some(ring) = &self.cut {
            clear_past(&mut out, w, h, ring);
        }
        out
    }
}

/// Clears the pixels of `rgba`, `w` by `h`, whose middles lie past the convex `ring`, 0 to 1 across and down it.
fn clear_past(rgba: &mut [u8], w: usize, h: usize, ring: &[(f64, f64)]) {
    if w == 0 {
        return;
    }
    let sides = || ring.iter().zip(ring.iter().cycle().skip(1));
    for (row, pixels) in rgba.chunks_exact_mut(w * 4).enumerate() {
        let y = (row as f64 + 0.5) / h as f64;
        // Where the ring starts and ends along this row.
        let (from, to) = sides()
            .filter(|(a, b)| (a.1 <= y) != (b.1 <= y))
            .map(|(a, b)| a.0 + (b.0 - a.0) * (y - a.1) / (b.1 - a.1))
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| (lo.min(x), hi.max(x)));
        for (column, px) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let x = (column as f64 + 0.5) / w as f64;
            if x < from || x > to {
                *px = [0; 4];
            }
        }
    }
}

impl Prim {
    /// An image's own pixels, `width` by `height` of straight RGBA: `rgba`, or worked out from its picture where that is empty.
    pub fn pixels<'a>(width: u32, height: u32, rgba: &'a [u8], full: &Option<Full>) -> Cow<'a, [u8]> {
        match full {
            Some(full) if rgba.is_empty() => full.rgba(width, height).into(),
            _ => rgba.into(),
        }
    }

    /// Existing painters use these primitives, in order; lettering keeps its exact fallback paint.
    pub fn paint(&self) -> &[Prim] {
        match self {
            Prim::Text { fallback, .. } => fallback,
            _ => std::slice::from_ref(self),
        }
    }
    pub(crate) fn paint_mut(&mut self) -> &mut [Prim] {
        match self {
            Prim::Text { fallback, .. } => fallback,
            _ => std::slice::from_mut(self),
        }
    }

    fn restyled(&self, f: &impl Fn(&Prim) -> Prim) -> Prim {
        match self {
            Prim::Text { frame, layout, fallback } => {
                Prim::Text { frame: *frame, layout: layout.clone(), fallback: fallback.iter().map(f).collect() }
            }
            _ => f(self),
        }
    }

    /// Whether it is `o` to the bit: what it paints, where, in what. Lettering by its paint.
    pub fn same_as(&self, o: &Prim) -> bool {
        let pts = |x: &[(f32, f32)], y: &[(f32, f32)]| {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| p.0.to_bits() == q.0.to_bits() && p.1.to_bits() == q.1.to_bits())
        };
        let bits = |x: &Option<Vec<f32>>, y: &Option<Vec<f32>>| match (x, y) {
            (Some(x), Some(y)) => x.len() == y.len() && x.iter().zip(y).all(|(a, b)| a.to_bits() == b.to_bits()),
            (None, None) => true,
            _ => false,
        };
        match (self, o) {
            (Prim::Text { frame: f, layout: l, fallback: x }, Prim::Text { frame: g, layout: m, fallback: y }) => {
                f == g && (std::sync::Arc::ptr_eq(l, m) || l == m) && x.len() == y.len() && x.iter().zip(y).all(|(p, q)| p.same_as(q))
            }
            (Prim::Fill { rings: r, color: c }, Prim::Fill { rings: s, color: e }) => {
                c == e && r.len() == s.len() && r.iter().zip(s).all(|(x, y)| pts(x, y))
            }
            (
                Prim::Line { pts: p, width: w, color: c, dash: x, closed: k },
                Prim::Line { pts: q, width: v, color: e, dash: y, closed: l },
            ) => pts(p, q) && w.to_bits() == v.to_bits() && c == e && k == l && bits(x, y),
            (
                Prim::Image { at: p, width: w, height: h, rgba: r, ink: i, angle: a, full: f },
                Prim::Image { at: q, width: v, height: g, rgba: s, ink: j, angle: b, full: l },
            ) => pts(&[*p], &[*q]) && w == v && h == g && i == j && a.to_bits() == b.to_bits() && r == s && f == l,
            _ => false,
        }
    }

    /// What it paints, hashed into `h`: the same for primitives [`Prim::same_as`] each other, by their paint (lettering's
    /// fallback, a picture's size and place).
    pub fn hash_paint(&self, h: &mut impl std::hash::Hasher) {
        for p in self.paint() {
            match p {
                Prim::Fill { rings, color } => {
                    h.write_u8(1);
                    h.write_u32(u32::from(color.0) << 16 | u32::from(color.1) << 8 | u32::from(color.2));
                    for r in rings {
                        h.write_usize(r.len());
                        r.iter().for_each(|q| h.write_u64(u64::from(q.0.to_bits()) << 32 | u64::from(q.1.to_bits())));
                    }
                }
                Prim::Line { pts, width, color, dash, closed } => {
                    h.write_u8(2);
                    h.write_u32(width.to_bits());
                    h.write_u32(u32::from(color.0) << 16 | u32::from(color.1) << 8 | u32::from(color.2));
                    h.write_u8(u8::from(*closed));
                    dash.iter().flatten().for_each(|v| h.write_u32(v.to_bits()));
                    h.write_usize(pts.len());
                    pts.iter().for_each(|q| h.write_u64(u64::from(q.0.to_bits()) << 32 | u64::from(q.1.to_bits())));
                }
                Prim::Image { at, width, height, .. } => {
                    h.write_u8(3);
                    h.write_u64(u64::from(at.0.to_bits()) << 32 | u64::from(at.1.to_bits()));
                    h.write_u32(*width);
                    h.write_u32(*height);
                }
                Prim::Text { .. } => h.write_u8(4),
            }
        }
    }

    /// Its points, px: a fill's rings', a line's, a picture's corners, or those of what it is cut to.
    pub fn points(&self) -> Vec<(f32, f32)> {
        match self {
            Prim::Text { fallback, .. } => fallback.iter().flat_map(Prim::points).collect(),
            Prim::Fill { rings, .. } => rings.iter().flatten().copied().collect(),
            Prim::Line { pts, .. } => pts.clone(),
            Prim::Image { at, width, height, angle, full, .. } => Prim::image_ring(*at, *width, *height, *angle, full),
        }
    }

    /// The same, `dx` px right and `dy` down.
    pub(crate) fn moved(self, dx: f32, dy: f32) -> Prim {
        let mv = |pts: Vec<(f32, f32)>| pts.into_iter().map(|(x, y)| (x + dx, y + dy)).collect();
        match self {
            Prim::Text { mut frame, layout, fallback } => {
                frame.at = (frame.at.0 + dx, frame.at.1 + dy);
                Prim::Text { frame, layout, fallback: fallback.into_iter().map(|p| p.moved(dx, dy)).collect() }
            }
            Prim::Fill { rings, color } => Prim::Fill { rings: rings.into_iter().map(mv).collect(), color },
            Prim::Line { pts, width, color, dash, closed } => Prim::Line { pts: mv(pts), width, color, dash, closed },
            Prim::Image { at, width, height, rgba, ink, angle, full } => {
                Prim::Image { at: (at.0 + dx, at.1 + dy), width, height, rgba, ink, angle, full }
            }
        }
    }

    /// The same, turned `angle` radians about `about`, in the drawing's pixels (y down; a positive angle looks
    /// clockwise). Lettering carries its frame's angle and turns its fallback paint; a picture carries its own angle,
    /// so a painter turns it exactly, without resampling its pixels.
    pub(crate) fn rotated(self, about: (f32, f32), angle: f32) -> Prim {
        let (sin, cos) = snap_sin_cos(angle.sin_cos());
        let at = |(x, y): (f32, f32)| {
            let (dx, dy) = (x - about.0, y - about.1);
            (about.0 + dx * cos - dy * sin, about.1 + dx * sin + dy * cos)
        };
        let pts = |pts: Vec<(f32, f32)>| pts.into_iter().map(&at).collect();
        match self {
            Prim::Text { mut frame, layout, fallback } => {
                frame.at = at(frame.at);
                frame.angle += angle;
                Prim::Text { frame, layout, fallback: fallback.into_iter().map(|p| p.rotated(about, angle)).collect() }
            }
            Prim::Fill { rings, color } => {
                Prim::Fill { rings: rings.into_iter().map(|r| r.into_iter().map(&at).collect()).collect(), color }
            }
            Prim::Line { pts: line, width, color, dash, closed } => Prim::Line { pts: pts(line), width, color, dash, closed },
            Prim::Image { at: corner, width, height, rgba, ink, angle: turn, full } => {
                let (w, h) = (width as f32 / 2.0, height as f32 / 2.0);
                let middle = at((corner.0 + w, corner.1 + h));
                Prim::Image { at: (middle.0 - w, middle.1 - h), width, height, rgba, ink, angle: turn + angle, full }
            }
        }
    }

    /// The pixels from `(x0, y0)` to `(x1, y1)` of an image `width` by `height` px, and the part of its picture they show.
    pub(crate) fn image_part(
        (width, height): (u32, u32),
        rgba: &[u8],
        full: Option<Full>,
        (x0, y0): (u32, u32),
        (x1, y1): (u32, u32),
    ) -> (Vec<u8>, Option<Full>) {
        let row = (x1 - x0) as usize * 4;
        let mut kept = Vec::with_capacity(if rgba.is_empty() { 0 } else { row * (y1 - y0) as usize });
        for y in y0..y1 {
            let from = (y as usize * width as usize + x0 as usize) * 4;
            kept.extend_from_slice(rgba.get(from..from + row).unwrap_or_default());
        }
        let share = |x: u32, y: u32| (f64::from(x) / f64::from(width), f64::from(y) / f64::from(height));
        (kept, full.map(|f| f.within(share(x0, y0), share(x1, y1))))
    }

    /// An image's corners, clockwise from its top left, turned about its middle by `angle`.
    fn image_corners(at: (f32, f32), width: u32, height: u32, angle: f32) -> Vec<(f32, f32)> {
        let plain = Prim::corners(at, width, height);
        if !(angle.is_finite() && angle != 0.0) {
            return plain;
        }
        let middle = (at.0 + width as f32 / 2.0, at.1 + height as f32 / 2.0);
        let (sin, cos) = snap_sin_cos(angle.sin_cos());
        plain
            .into_iter()
            .map(|(x, y)| {
                let (dx, dy) = (x - middle.0, y - middle.1);
                (middle.0 + dx * cos - dy * sin, middle.1 + dx * sin + dy * cos)
            })
            .collect()
    }

    /// The ring of an image, px, where it shows anything: its corners, or what it is cut to.
    fn image_ring(at: (f32, f32), width: u32, height: u32, angle: f32, full: &Option<Full>) -> Vec<(f32, f32)> {
        let corners = Prim::image_corners(at, width, height, angle);
        let Some(ring) = full.as_ref().and_then(|f| f.cut.as_ref()) else { return corners };
        let [origin, across, _, down] = corners[..] else { return corners };
        let along = |x: f64, y: f64, o: f32, a: f32, d: f32| (f64::from(o) + f64::from(a - o) * x + f64::from(d - o) * y) as f32;
        ring.iter().map(|&(x, y)| (along(x, y, origin.0, across.0, down.0), along(x, y, origin.1, across.1, down.1))).collect()
    }

    /// A turned image cut to the box from pixel `lo` to `hi`: its pixels, and what it shows, cut to the ring of it inside; none
    /// where nothing of it is. It keeps its place and its size, which its turn is about.
    pub(crate) fn cut_turned(
        (at, width, height, angle): ((f32, f32), u32, u32, f32),
        rgba: &[u8],
        full: &Option<Full>,
        (lo, hi): ((f32, f32), (f32, f32)),
    ) -> Option<(Vec<u8>, Option<Full>)> {
        let ring = Prim::image_ring(at, width, height, angle, full);
        let inside = clip_ring(&ring, lo, hi);
        if inside.len() < 3 {
            return None;
        }
        if inside == ring || ring.iter().all(|p| (lo.0..=hi.0).contains(&p.0) && (lo.1..=hi.1).contains(&p.1)) {
            return Some((rgba.to_vec(), full.clone()));
        }
        // Turned back, 0 to 1 across and down it.
        let (sin, cos) = snap_sin_cos(angle.sin_cos());
        let (sin, cos) = (f64::from(sin), f64::from(cos));
        let (w, h) = (f64::from(width), f64::from(height));
        let (mx, my) = (f64::from(at.0) + w / 2.0, f64::from(at.1) + h / 2.0);
        let share = |&(x, y): &(f32, f32)| {
            let (dx, dy) = (f64::from(x) - mx, f64::from(y) - my);
            (0.5 + (dx * cos + dy * sin) / w, 0.5 + (dy * cos - dx * sin) / h)
        };
        let cut: Vec<(f64, f64)> = inside.iter().map(share).collect();
        let mut rgba = rgba.to_vec();
        let full = match full {
            Some(f) if rgba.is_empty() => Some(Full { cut: Some(cut), ..f.clone() }),
            _ => {
                clear_past(&mut rgba, width as usize, height as usize, &cut);
                full.clone().map(|f| Full { cut: Some(cut), ..f })
            }
        };
        Some((rgba, full))
    }

    /// An image's corners, clockwise from its top left.
    fn corners(at: (f32, f32), width: u32, height: u32) -> Vec<(f32, f32)> {
        let (w, h) = (width as f32, height as f32);
        vec![at, (at.0 + w, at.1), (at.0 + w, at.1 + h), (at.0, at.1 + h)]
    }

    /// What of it lies inside the box from pixel `lo` to `hi`: a fill's rings clipped, a line in
    /// the pieces inside, a picture's whole pixels inside.
    pub(crate) fn cropped(self, lo: (f32, f32), hi: (f32, f32)) -> Vec<Prim> {
        let mm = |p: (f32, f32)| P2(f64::from(p.0), f64::from(p.1));
        let px = |p: P2| (p.0 as f32, p.1 as f32);
        match self {
            Prim::Text { frame, layout, fallback } => {
                let fallback: Vec<_> = fallback.into_iter().flat_map(|p| p.cropped(lo, hi)).collect();
                if fallback.is_empty() { Vec::new() } else { vec![Prim::Text { frame, layout, fallback }] }
            }
            Prim::Fill { rings, color } => {
                let rings: Vec<Vec<(f32, f32)>> = rings.iter().map(|r| clip_ring(r, lo, hi)).filter(|r| r.len() >= 3).collect();
                if rings.is_empty() { Vec::new() } else { vec![Prim::Fill { rings, color }] }
            }
            Prim::Line { pts, width, color, dash, closed } => {
                let inside = |p: &(f32, f32)| (lo.0..=hi.0).contains(&p.0) && (lo.1..=hi.1).contains(&p.1);
                if pts.iter().all(inside) {
                    return vec![Prim::Line { pts, width, color, dash, closed }];
                }
                let close = closed.then(|| pts.last().copied().zip(pts.first().copied())).flatten();
                let mut runs: Vec<Vec<(f32, f32)>> = Vec::new();
                for (a, b) in pts.iter().copied().zip(pts.iter().copied().skip(1)).chain(close) {
                    let Some((p, q)) = clip(mm(a), mm(b), mm(lo), mm(hi)) else { continue };
                    let (p, q) = (px(p), px(q));
                    match runs.last_mut() {
                        Some(run) if run.last() == Some(&p) => run.push(q),
                        _ => runs.push(vec![p, q]),
                    }
                }
                runs.into_iter().map(|pts| Prim::Line { pts, width, color, dash: dash.clone(), closed: false }).collect()
            }
            Prim::Image { at, width, height, rgba, ink, angle, full } if angle.is_finite() && angle != 0.0 => {
                Prim::cut_turned((at, width, height, angle), &rgba, &full, (lo, hi))
                    .map(|(rgba, full)| Prim::Image { at, width, height, rgba, ink, angle, full })
                    .into_iter()
                    .collect()
            }
            Prim::Image { at, width, height, rgba, ink, angle, full } => {
                let side = |lo: f32, hi: f32, from: f32, n: u32| {
                    let first = (lo - from).ceil().clamp(0.0, n as f32) as u32;
                    (first, ((hi - from).floor().clamp(0.0, n as f32) as u32).max(first))
                };
                let ((x0, x1), (y0, y1)) = (side(lo.0, hi.0, at.0, width), side(lo.1, hi.1, at.1, height));
                if x1 == x0 || y1 == y0 {
                    return Vec::new();
                }
                let (kept, full) = Prim::image_part((width, height), &rgba, full, (x0, y0), (x1, y1));
                let at = (at.0 + x0 as f32, at.1 + y0 as f32);
                vec![Prim::Image { at, width: x1 - x0, height: y1 - y0, rgba: kept, ink, angle, full }]
            }
        }
    }
}

/// Model millimetres (y up) to image pixels (y down). In a section or elevation, the first
/// coordinate runs along its line from its start, the second up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// Pixels per millimetre.
    pub scale: f64,
    pub cx: f64,
    pub cy: f64,
    pub width: u32,
    pub height: u32,
    /// How far the model is turned on screen about the view's middle, degrees counter-clockwise: a plan oriented to true
    /// north turns it by the angle to true north ([`view_angle`]); 0, project north up.
    pub angle: f64,
}

impl View {
    /// The turn's sine and cosine; none for a view not turned, which takes the plain path.
    fn turn(&self) -> Option<(f64, f64)> {
        (self.angle != 0.0 && self.angle.is_finite()).then(|| self.angle.to_radians().sin_cos())
    }

    pub fn px(&self, p: P2) -> (f32, f32) {
        let (mut dx, mut dy) = (p.0 - self.cx, p.1 - self.cy);
        if let Some((sin, cos)) = self.turn() {
            (dx, dy) = (dx * cos - dy * sin, dx * sin + dy * cos);
        }
        ((f64::from(self.width) / 2.0 + dx * self.scale) as f32, (f64::from(self.height) / 2.0 - dy * self.scale) as f32)
    }

    /// The model point at a pixel: the inverse of [`View::px`].
    pub fn mm(&self, (x, y): (f32, f32)) -> P2 {
        let (mut dx, mut dy) =
            ((f64::from(x) - f64::from(self.width) / 2.0) / self.scale, -(f64::from(y) - f64::from(self.height) / 2.0) / self.scale);
        if let Some((sin, cos)) = self.turn() {
            (dx, dy) = (dx * cos + dy * sin, -dx * sin + dy * cos);
        }
        P2(self.cx + dx, self.cy + dy)
    }

    /// A model direction (a vector, mm) as it runs on screen, px: x right, y down.
    pub fn along(&self, v: P2) -> (f64, f64) {
        let (mut dx, mut dy) = (v.0, v.1);
        if let Some((sin, cos)) = self.turn() {
            (dx, dy) = (dx * cos - dy * sin, dx * sin + dy * cos);
        }
        (dx * self.scale, -dy * self.scale)
    }

    /// The model box the view shows: its four corners' bounds, the whole of it however it is turned.
    pub fn shown(&self) -> [P2; 2] {
        let (w, h) = (self.width as f32, self.height as f32);
        let corners = [self.mm((0.0, 0.0)), self.mm((w, 0.0)), self.mm((0.0, h)), self.mm((w, h))];
        let lo = corners.iter().fold(P2(f64::MAX, f64::MAX), |a, p| P2(a.0.min(p.0), a.1.min(p.1)));
        let hi = corners.iter().fold(P2(f64::MIN, f64::MIN), |a, p| P2(a.0.max(p.0), a.1.max(p.1)));
        [lo, hi]
    }
}

pub struct Drawing {
    pub view: View,
    pub prims: Vec<Prim>,
    /// The element each primitive draws, for picking and highlighting.
    pub owners: Vec<Option<Id>>,
    /// What each primitive draws of its element, for overrides.
    pub parts: Vec<Part>,
    /// The pen each stroke or pattern dot is drawn in, for [`Drawing::weigh`] to size; none for other fills, pictures, lettering and
    /// what is sized already (a view's lines on a sheet).
    pub pens: Vec<Option<Pen>>,
    /// The subcategory each primitive is drawn in (`dooropening`), for its object style and the view's overrides of it; none,
    /// its owner's category. It may be shorter than `prims`, which a primitive pushed past it isn't in.
    pub(crate) subs: Vec<Option<&'static str>>,
    /// The end cap each primitive is drawn with; may be shorter than `prims`, defaulting to [`crate::lines::LineCap::Round`].
    pub(crate) caps: Vec<crate::lines::LineCap>,
    regions: regions::Layers,
    /// What it could not draw as asked, in English (a fill pattern too dense, or unsupported lettering): for a front end to say.
    pub notes: Vec<String>,
    /// The shared nested instances (T6b) drawn as part of their hosts' primitives: what Tab reaches inside a host, and what
    /// a front end outlines where one is selected or under the cursor.
    pub nested: Vec<NestedPick>,
    /// A sheet's views, schedules and tables where they stand on it, in the order they are drawn ([`crate::sheet::Frame`]):
    /// what a front end draws round one under the pointer or selected, with no view framed again.
    pub frames: Vec<crate::sheet::Frame>,
    /// What the pens draw in this view, mm on paper: the project's line weights at its scale.
    pub(crate) weights: Weights,
    /// The element being drawn now, and the part of it.
    owner: Option<Id>,
    pub(crate) part: Part,
    sub: Option<&'static str>,
    cap: crate::lines::LineCap,
    /// How big annotation is drawn, times the pixels it is drawn in: see [`annotation`].
    pub(crate) k: f32,
    /// How many times [`sheet::DENSITY`] pixels a mm of the paper the view stands for is, so the pens' size: `k`, not
    /// clamped ([`paper_of`]).
    paper: f32,
    /// How much of what the view cuts it draws.
    detail: Detail,
    pattern_styles: std::collections::BTreeMap<Id, [crate::graphics::Style; 2]>,
    /// How far, percent, a plan sees through the surface patterns of each element its view makes transparent ([`see_through`]).
    transparencies: std::collections::BTreeMap<Id, u8>,
    /// What a pick takes before anything under it: Site's points, which stand on walls' corners and the like.
    pub(crate) on_top: Vec<Id>,
    /// The pixels its image fills cover so far, held to [`MAX_IMAGE_FILL`].
    pictured: usize,
    /// Whether something was left out, or drawn plainer, for how much of it the view shows: a view of less may draw it whole.
    pub limited: bool,
    /// The lowest and the highest a section or an elevation shows, mm, which its grids run past.
    heights: Option<(f64, f64)>,
    /// Where its primitives are, for picking: made when it is first picked from, once it is finished.
    grid: std::sync::OnceLock<pick::Grid>,
    /// The pass of a plan's draw each primitive was drawn in, and the element that pass was drawing then, for a plan drawn again
    /// after an edit to put what it draws again in their places (`again.rs`). As long as `prims` once [`Drawing::mark`]ed; a pass
    /// over no one element has none.
    pub(crate) stages: Vec<u16>,
    pub(crate) drawers: Vec<Option<Id>>,
    stage: u16,
    drawer: Option<Id>,
}

/// A shared nested instance's element (`id`, T6b) as a plan draws it inside its host component (`host`), which owns the
/// primitives: the outlines of its solids, in pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct NestedPick {
    pub id: Id,
    pub host: Id,
    /// How deep it is nested: 1 for an instance its host's family places, 2 for one inside that, and so on. Tab reaches the
    /// shallower first.
    pub depth: usize,
    pub rings: Vec<Vec<(f32, f32)>>,
    /// Its plan symbols' lines, open, for a family of symbols alone.
    pub lines: Vec<Vec<(f32, f32)>>,
}

impl NestedPick {
    /// How far pixel `p` is from it: less than nothing inside an outline.
    pub fn distance(&self, p: P2) -> f64 {
        let mut best = f64::INFINITY;
        for l in &self.lines {
            for w in l.windows(2) {
                let (a, b) = (P2(f64::from(w[0].0), f64::from(w[0].1)), P2(f64::from(w[1].0), f64::from(w[1].1)));
                best = best.min(geom::dist_to_segment(p, a, b));
            }
        }
        for r in &self.rings {
            let ring: Vec<P2> = r.iter().map(|&(x, y)| P2(f64::from(x), f64::from(y))).collect();
            if geom::contains(&ring, p) {
                return -1.0;
            }
            for (a, b) in geom::ring_edges(&ring) {
                best = best.min(geom::dist_to_segment(p, a, b));
            }
        }
        best
    }
}

/// The elements of a ranked pick, in its order.
fn ids_of(found: Vec<(Id, f64)>) -> Vec<Id> {
    found.into_iter().map(|(id, _)| id).collect()
}

impl Drawing {
    /// Paint primitives in drawing order, paired with their top-level index for ownership and style.
    pub fn paint_prims(&self) -> impl DoubleEndedIterator<Item = (usize, &Prim)> {
        self.prims.iter().enumerate().flat_map(|(i, p)| p.paint().iter().map(move |p| (i, p)))
    }

    /// The pixels `rgba` of image `i`, its corner, width and height given, laid on what is drawn under it where a placed picture
    /// is among that: opaque, for a page with nothing see-through. None where no picture is under it.
    pub(crate) fn under_image(&self, i: usize, (at, width, height): ((f32, f32), u32, u32), rgba: &[u8]) -> Option<Vec<u8>> {
        let (lo, hi) = (at, (at.0 + width as f32, at.1 + height as f32));
        let meets = |p: &Prim| {
            let ends = |f: fn(&(f32, f32)) -> f32| p.points().iter().map(f).fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(v), b.max(v)));
            let (x, y) = (ends(|p| p.0), ends(|p| p.1));
            x.0 < hi.0 && x.1 > lo.0 && y.0 < hi.1 && y.1 > lo.1
        };
        let under: Vec<&Prim> = self.prims.iter().take(i).filter(|p| meets(p)).collect();
        if !under.iter().any(|p| matches!(p, Prim::Image { full: Some(_), .. })) {
            return None;
        }
        let (w, h) = (f64::from(width), f64::from(height));
        let mut d = Drawing::new(View { angle: 0.0, scale: 1.0, cx: w / 2.0, cy: h / 2.0, width, height });
        for p in under {
            d.push(p.clone().moved(-at.0, -at.1));
        }
        d.push(Prim::Image { at: (0.0, 0.0), width, height, rgba: rgba.to_vec(), ink: false, angle: 0.0, full: None });
        crate::render::rgba(&d, None).ok()
    }

    /// A copy through the same view, each primitive as `f` makes it, its owners, parts and pens kept: how it prints in other
    /// colours or other lines. For lettering, `f` sees its fallback paint; placement and layout are kept.
    pub fn restyled(&self, f: impl Fn(&Prim) -> Prim) -> Drawing {
        let mut d = Drawing::new(self.view);
        d.prims = self.prims.iter().map(|p| p.restyled(&f)).collect();
        d.owners = self.owners.clone();
        d.parts = self.parts.clone();
        d.pens = self.pens.clone();
        d.caps = self.caps.clone();
        d.notes = self.notes.clone();
        d.nested = self.nested.clone();
        d
    }

    /// Turns every primitive from `start` on about `about` (drawing px) by `paper_angle` degrees counter-clockwise on
    /// the paper. The drawing's y is down, so the screen angle is its negative. Owners, parts, pens and subcategories
    /// stay aligned with the primitives; 0° touches nothing.
    pub(crate) fn rotate_from(&mut self, start: usize, about: (f32, f32), paper_angle: f64) {
        if !paper_angle.is_finite() || paper_angle == 0.0 || start >= self.prims.len() {
            return;
        }
        let (sin, cos) = sin_cos_degrees(-paper_angle);
        let angle = sin.atan2(cos);
        // Replaced one by one, never cloned: a picture's pixels are large.
        let dummy = Prim::Line { pts: Vec::new(), width: 0.0, color: Rgb(0, 0, 0), dash: None, closed: false };
        for p in &mut self.prims[start..] {
            let taken = std::mem::replace(p, dummy.clone());
            *p = taken.rotated(about, angle);
        }
    }

    /// Nothing yet, through `view`.
    pub fn new(view: View) -> Drawing {
        Drawing {
            view,
            prims: Vec::new(),
            owners: Vec::new(),
            parts: Vec::new(),
            pens: Vec::new(),
            subs: Vec::new(),
            caps: Vec::new(),
            regions: regions::Layers::default(),
            notes: Vec::new(),
            nested: Vec::new(),
            frames: Vec::new(),
            weights: Weights::default(),
            owner: None,
            part: Part::Projection,
            sub: None,
            cap: crate::lines::LineCap::Round,
            k: 1.0,
            paper: 1.0,
            detail: Detail::Fine,
            pattern_styles: std::collections::BTreeMap::new(),
            transparencies: std::collections::BTreeMap::new(),
            on_top: Vec::new(),
            pictured: 0,
            limited: false,
            heights: None,
            grid: std::sync::OnceLock::new(),
            stages: Vec::new(),
            drawers: Vec::new(),
            stage: 0,
            drawer: None,
        }
    }

    /// A copy of a plan's draw before it is finished, to finish: its primitives and what each is of, its pens, and the model layer
    /// its regions are over.
    pub(crate) fn copy(&self) -> Drawing {
        use rayon::prelude::*;
        let mut d = Drawing::new(self.view);
        // Each primitive cloned on its own, on every core: a storey's plan holds seventy thousand.
        d.prims = self.prims.par_iter().with_min_len(4096).cloned().collect();
        d.owners = self.owners.clone();
        d.parts = self.parts.clone();
        d.pens = self.pens.clone();
        d.subs = self.subs.clone();
        d.caps = self.caps.clone();
        d.notes = self.notes.clone();
        d.nested = self.nested.clone();
        (d.weights, d.part, d.k, d.paper, d.detail) = (self.weights, self.part, self.k, self.paper, self.detail);
        d.pattern_styles = self.pattern_styles.clone();
        d.on_top = self.on_top.clone();
        d.pictured = self.pictured;
        d.limited = self.limited;
        if self.regions.on() {
            d.regions = regions::Layers::new(self.regions.end(), None);
        }
        d
    }

    /// The primitives pushed since the last mark given the pass and element being drawn now.
    pub(crate) fn mark(&mut self) {
        let n = self.prims.len();
        self.stages.resize(n, self.stage);
        self.drawers.resize(n, self.drawer);
    }

    /// What is pushed next is of plan pass `stage`, of no one element until [`Drawing::drawing`] says.
    pub(crate) fn stage(&mut self, stage: u16) {
        self.mark();
        self.stage = stage;
        self.drawer = None;
    }

    /// What is pushed next is drawn for element `id`, whatever owns it.
    pub(crate) fn drawing(&mut self, id: Option<Id>) {
        if self.drawer != id {
            self.mark();
            self.drawer = id;
        }
    }
    /// Finish the model layer before view-specific regions and annotation are drawn.
    pub(crate) fn model_under_regions(&mut self, section: Option<Id>) {
        self.linked_under();
        self.regions = regions::Layers::new(self.prims.len(), section);
    }
    /// `under`'s primitives and notes put before this section's, as part of the model layer its regions are over.
    fn put_under(&mut self, under: &Drawing) {
        let n = under.prims.len();
        self.notes.extend(under.notes.iter().cloned());
        if n == 0 {
            return;
        }
        self.subs.resize(self.prims.len(), None);
        self.prims.splice(0..0, under.prims.iter().cloned());
        self.owners.splice(0..0, under.owners.iter().copied());
        self.parts.splice(0..0, under.parts.iter().copied());
        self.pens.splice(0..0, under.pens.iter().copied());
        self.subs.splice(0..0, under.subs.iter().copied().chain(std::iter::repeat(None)).take(n));
        if self.regions.on() {
            self.regions = regions::Layers::new(self.regions.end() + n, self.regions.section());
        }
    }
    /// The picture the section drawn under the regions is over, which they keep the ink of: given by whoever has it, else drawn
    /// when a region first wants it.
    pub(crate) fn picture(&mut self, m: &Model, section: Id, image: &Image) {
        if regions::wanted(m, section) {
            self.regions.picture(image, self.view);
        }
    }

    /// What the primitives pushed next draw.
    pub(crate) fn own(&mut self, owner: Option<Id>) {
        self.owner = owner;
    }
    /// The part of their element the primitives pushed next draw.
    pub(crate) fn part(&mut self, part: Part) {
        self.part = part;
    }
    pub(crate) fn push(&mut self, p: Prim) {
        self.push_pen(p, None);
    }
    /// The subcategory the primitives pushed next are drawn in.
    pub(crate) fn sub(&mut self, sub: Option<&'static str>) {
        self.sub = sub;
    }
    /// The subcategory of each primitive, as long as `prims`.
    fn take_subs(&mut self) -> Vec<Option<&'static str>> {
        let mut subs = std::mem::take(&mut self.subs);
        subs.resize(self.prims.len(), None);
        subs
    }
    /// The end cap of each primitive, as long as `prims`.
    pub(crate) fn take_caps(&mut self) -> Vec<crate::lines::LineCap> {
        let mut caps = std::mem::take(&mut self.caps);
        caps.resize(self.prims.len(), crate::lines::LineCap::Round);
        caps
    }
    /// The primitives from `from` on, and what each is of, taken off.
    fn cut_back(&mut self, from: usize) {
        self.prims.truncate(from);
        self.owners.truncate(from);
        self.parts.truncate(from);
        self.pens.truncate(from);
        self.subs.truncate(from);
        self.caps.truncate(from);
    }
    /// Whether the box of a primitive from `from` on meets `near`, a box in plan, mm.
    fn meets(&self, from: usize, near: [f64; 4]) -> bool {
        self.prims.iter().skip(from).map(pick::bounds).filter(|b| b[0] <= b[2]).any(|[x0, y0, x1, y1]| {
            let b = geom::ring_box(&[(x0, y0), (x1, y0), (x1, y1), (x0, y1)].map(|p| self.view.mm(p)), 0.0);
            b[0] <= near[2] && near[0] <= b[2] && b[1] <= near[3] && near[1] <= b[3]
        })
    }
    fn push_pen(&mut self, p: Prim, pen: Option<Pen>) {
        self.subs.resize(self.prims.len(), None);
        self.subs.push(self.sub);
        if self.cap != crate::lines::LineCap::Round || !self.caps.is_empty() {
            self.caps.resize(self.prims.len(), crate::lines::LineCap::Round);
            self.caps.push(self.cap);
        }
        self.prims.push(p);
        self.owners.push(self.owner);
        self.parts.push(self.part);
        self.pens.push(pen);
    }
    /// A line through pixels `pts` in `pen`, `dash`ed if it says.
    pub(crate) fn stroke(&mut self, pts: Vec<(f32, f32)>, pen: Pen, color: Rgb, dash: Option<Vec<f32>>, closed: bool) {
        let width = self.width(pen);
        self.push_pen(Prim::Line { pts, width, color, dash, closed }, Some(pen));
    }
    /// One shared path for detail lines, region boundaries and table rules, in paper units.
    pub(crate) fn styled(&mut self, m: &Model, st: &crate::lines::LineStyle, mut pts: Vec<(f32, f32)>, closed: bool) {
        let k = sheet::DENSITY as f32 * self.paper;
        let pattern = st.pattern.as_ref().and_then(|n| m.line_patterns.get(n));
        let color = Rgb(st.color[0], st.color[1], st.color[2]);
        let prev_cap = std::mem::replace(&mut self.cap, st.cap);
        if let Some(p) = pattern.filter(|p| !p.is_dash()) {
            if closed && let Some(first) = pts.first().copied() {
                pts.push(first);
            }
            let part = std::mem::replace(&mut self.part, Part::LinePattern);
            for graphic in p.geometry(&pts, k, (self.weights.mm(st.pen, true) * sheet::DENSITY) as f32 * self.paper, color) {
                self.push_pen(graphic.prim, graphic.weighted.then_some(st.pen));
            }
            self.part = part;
        } else {
            self.stroke(pts, st.pen, color, pattern.and_then(|p| p.dash(k)), closed);
        }
        self.cap = prev_cap;
    }

    /// Each line's width as its pen draws it in this view, as annotation where `annotation` says its owner is, else as
    /// the model: the last step of drawing a view, once its overrides have set their pens.
    pub(crate) fn weigh(&mut self, annotation: impl Fn(Option<Id>) -> bool) {
        let (weights, k, subs) = (self.weights, self.paper, &self.subs);
        for (i, ((prim, owner), pen)) in self.prims.iter_mut().zip(&self.owners).zip(&self.pens).enumerate() {
            let Some(pen) = pen else { continue };
            let symbol = subs.get(i).copied().flatten() == Some(SYMBOL);
            let width = (weights.mm(*pen, symbol || annotation(*owner)) * sheet::DENSITY) as f32 * k;
            match prim {
                Prim::Line { width: w, .. } => *w = width,
                // Only dot fills carry a pen. Other fills and font outlines keep their geometry.
                Prim::Fill { rings, .. } => {
                    let bounds = rings.iter().flatten().fold(((f32::MAX, f32::MAX), (f32::MIN, f32::MIN)), |(lo, hi), &(x, y)| {
                        ((lo.0.min(x), lo.1.min(y)), (hi.0.max(x), hi.1.max(y)))
                    });
                    let ((l, t), (r, b)) = bounds;
                    let diameter = r - l;
                    if diameter > 0.0 && diameter.is_finite() {
                        let k = if width > 0.0 { width } else { 1.0 } / diameter;
                        let (cx, cy) = ((l + r) * 0.5, (t + b) * 0.5);
                        for (x, y) in rings.iter_mut().flatten() {
                            *x = cx + (*x - cx) * k;
                            *y = cy + (*y - cy) * k;
                        }
                    }
                }
                _ => {}
            }
        }
    }
    /// What a link builds, first, so what the project draws lies over it: each kept in the order it was drawn in.
    pub(crate) fn linked_under(&mut self) {
        let under = |o: &Option<Id>| o.is_some_and(crate::link::is_linked);
        if !self.owners.iter().any(under) {
            return;
        }
        let subs = self.take_subs();
        let caps = self.take_caps();
        self.mark();
        let prims = std::mem::take(&mut self.prims);
        type Kept = (Prim, Option<Id>, Part, Option<Pen>, Option<&'static str>, crate::lines::LineCap, u16, Option<Id>);
        let mut all: Vec<Kept> = prims
            .into_iter()
            .zip(std::mem::take(&mut self.owners))
            .zip(std::mem::take(&mut self.parts))
            .zip(std::mem::take(&mut self.pens))
            .zip(subs)
            .zip(caps)
            .zip(std::mem::take(&mut self.stages).into_iter().zip(std::mem::take(&mut self.drawers)))
            .map(|((((((p, o), part), pen), sub), cap), (stage, drawer))| (p, o, part, pen, sub, cap, stage, drawer))
            .collect();
        all.sort_by_key(|(_, o, ..)| !under(o));
        for (p, o, part, pen, sub, cap, stage, drawer) in all {
            self.prims.push(p);
            self.owners.push(o);
            self.parts.push(part);
            self.pens.push(pen);
            self.subs.push(sub);
            self.caps.push(cap);
            self.stages.push(stage);
            self.drawers.push(drawer);
        }
    }
    /// Every line and fill of the elements in `ids` lightened toward the paper as `fade` says: a plan's underlay.
    fn fade_owned(&mut self, ids: &std::collections::BTreeSet<Id>, fade: crate::graphics::Fade) {
        if ids.is_empty() {
            return;
        }
        for (prim, owner) in self.prims.iter_mut().zip(&self.owners) {
            if !owner.is_some_and(|o| ids.contains(&o)) {
                continue;
            }
            for p in prim.paint_mut() {
                match p {
                    Prim::Line { color, .. } | Prim::Fill { color, .. } => *color = fade.apply(*color),
                    Prim::Image { .. } | Prim::Text { .. } => {}
                }
            }
        }
    }

    /// The solid fills of a surface pushed since `from` (a floor's pattern or its background, filled), first, in the order they
    /// were drawn in: under all else pushed since, so a room's colour lies over them and under their lines.
    fn solid_fills_under(&mut self, from: usize, stage: u16) {
        fn put<T>(v: &mut Vec<T>, from: usize, order: &[usize]) {
            let mut tail: Vec<Option<T>> = v.drain(from.min(v.len())..).map(Some).collect();
            v.extend(order.iter().filter_map(|&i| tail.get_mut(i.checked_sub(from)?).and_then(Option::take)));
        }
        let solid = |i: &usize| {
            self.parts.get(*i).is_some_and(|p| p.is_pattern())
                && matches!(self.pens.get(*i), Some(None))
                && matches!(self.prims.get(*i), Some(Prim::Fill { .. }))
        };
        let mut order: Vec<usize> = (from..self.prims.len()).collect();
        if !order.iter().any(solid) {
            return;
        }
        order.sort_by_key(|i| !solid(i));
        let solids: Vec<usize> = order.iter().copied().filter(solid).collect();
        // Those put first are of a pass of their own, before the rest: so a plan drawn again puts them there.
        self.mark();
        for i in solids {
            if let Some(s) = self.stages.get_mut(i) {
                *s = stage;
            }
        }
        put(&mut self.prims, from, &order);
        put(&mut self.owners, from, &order);
        put(&mut self.parts, from, &order);
        put(&mut self.pens, from, &order);
        put(&mut self.stages, from, &order);
        put(&mut self.drawers, from, &order);
        // Their subcategories and caps with them, or a floor's framing lines would take another primitive's.
        let mut subs = self.take_subs();
        put(&mut subs, from, &order);
        self.subs = subs;
        if !self.caps.is_empty() {
            let mut caps = self.take_caps();
            put(&mut caps, from, &order);
            self.caps = caps;
        }
    }
    /// Each line marked [`BY_CATEGORY`] (or [`BY_CATEGORY_OWN_COLOUR`]) in the pen its owner's object style gives, cut or in
    /// projection as its part is: before a view's overrides set theirs.
    ///
    /// A line marked [`BY_CATEGORY`] takes the style's colour too; one marked [`BY_CATEGORY_OWN_COLOUR`] keeps its own, ink
    /// or any other (the mark is on the line: no colour is told apart by its value). Either takes the style's line pattern,
    /// one of `patterns` by name, where the line is solid and isn't lettering: dashes as a line style's are drawn, and a
    /// pattern of waves, offsets or text drawn piece by piece as a detail line in that style is.
    pub(crate) fn by_category(
        &mut self,
        patterns: &std::collections::BTreeMap<String, crate::lines::LinePattern>,
        style: impl Fn(Option<Id>, Option<&'static str>) -> ObjectStyle,
    ) {
        let (subs, px_per_mm) = (&self.subs, sheet::DENSITY as f32 * self.paper);
        // The lines a pattern of more than dashes draws, each by its index, with that pattern.
        let mut drawn: Vec<(usize, &crate::lines::LinePattern)> = Vec::new();
        // An element's primitives come one after another: its style is asked once for them.
        let mut last: Option<(StyleKey, ObjectStyle)> = None;
        let lines = self.prims.iter_mut().zip(self.pens.iter_mut()).zip(&self.owners).zip(&self.parts).enumerate();
        for (i, (((prim, pen), owner), part)) in lines {
            let Some(mark) = pen.filter(|p| crate::styles::by_category(*p)) else { continue };
            let key = (*owner, subs.get(i).copied().flatten());
            if last.as_ref().is_none_or(|(k, _)| *k != key) {
                last = Some((key, style(key.0, key.1)));
            }
            let Some((_, st)) = &last else { continue };
            *pen = Some(if *part == Part::Cut { st.cut } else { st.projection });
            let Prim::Line { color, dash, .. } = prim else { continue };
            if mark == BY_CATEGORY
                && let Some([r, g, b]) = st.color
            {
                *color = Rgb(r, g, b);
            }
            let Some(pattern) = st.pattern.as_ref().and_then(|n| patterns.get(n)) else { continue };
            if dash.is_some() || *part == Part::Text {
                continue;
            }
            if pattern.is_dash() {
                *dash = pattern.dash(px_per_mm);
            } else {
                drawn.push((i, pattern));
            }
        }
        if drawn.is_empty() {
            return;
        }
        // Each such line in the pieces its pattern draws, in its place among the rest, with its owner, pen, subcategory and cap:
        // their lines as the line was (cut or seen), their dots and lettering as a pattern's.
        let (subs, caps) = (self.take_subs(), self.take_caps());
        let prims = std::mem::take(&mut self.prims);
        let (owners, parts, pens) = (std::mem::take(&mut self.owners), std::mem::take(&mut self.parts), std::mem::take(&mut self.pens));
        let mut next = drawn.into_iter().peekable();
        let each = prims.into_iter().zip(owners).zip(parts).zip(pens).zip(subs).zip(caps);
        for (i, (((((prim, owner), part), pen), sub), cap)) in each.enumerate() {
            self.sub = sub;
            let pattern = next.next_if(|(j, _)| *j == i).map(|(_, p)| p);
            match (pattern, &prim, pen) {
                (Some(pattern), Prim::Line { pts, color, closed, .. }, Some(pen)) => {
                    let mut pts = pts.clone();
                    if *closed && let Some(first) = pts.first().copied() {
                        pts.push(first);
                    }
                    for graphic in pattern.geometry(&pts, px_per_mm, self.width(pen), *color) {
                        let of = if matches!(graphic.prim, Prim::Line { .. }) { part } else { Part::LinePattern };
                        keep(self, graphic.prim, owner, of, graphic.weighted.then_some(pen), cap);
                    }
                }
                _ => keep(self, prim, owner, part, pen, cap),
            }
        }
        self.sub = None;
    }
    /// `rings` filled, each turned the same way round, so where they overlap or meet they fill as one.
    pub(crate) fn fill(&mut self, rings: &[Vec<P2>], color: Rgb) {
        if rings.is_empty() {
            return;
        }
        let rings = rings
            .iter()
            .map(|r| {
                let mut r: Vec<P2> = if geom::area(r) < 0.0 { r.iter().rev().copied().collect() } else { r.clone() };
                r.dedup();
                r.iter().map(|p| self.view.px(*p)).collect()
            })
            .collect();
        self.push(Prim::Fill { rings, color });
    }
    /// `pts` joined in `pen`, as wide as it is on the paper the view stands for.
    pub(crate) fn line(&mut self, pts: &[P2], pen: Pen, color: Rgb, closed: bool) {
        let pts = pts.iter().map(|p| self.view.px(*p)).collect();
        self.stroke(pts, pen, color, None, closed);
    }
    /// [`Drawing::line`], dashed.
    pub(crate) fn dashed(&mut self, pts: &[P2], pen: Pen, color: Rgb, closed: bool) {
        let pts = pts.iter().map(|p| self.view.px(*p)).collect();
        let dash = self.dash(&DASHED);
        self.stroke(pts, pen, color, dash, closed);
    }
    /// A model line's dashes, `pattern` its on and off lengths in pixels of a sheet's drawing, on the paper this view stands
    /// for: they zoom with it, as its pens do ([`on_paper`]).
    pub(crate) fn dash(&self, pattern: &[f32]) -> Option<Vec<f32>> {
        on_paper(pattern, self.paper)
    }
    /// An annotation line's dashes (a grid's, a level's, a section's mark), as big as its lettering ([`Drawing::k`]).
    fn note_dash(&self, pattern: &[f32]) -> Option<Vec<f32>> {
        on_paper(pattern, self.k)
    }
    /// How many times [`sheet::DENSITY`] pixels a mm of the paper this view stands for is: what its pens, dashes and
    /// drafting patterns are sized by.
    pub(crate) fn paper(&self) -> f32 {
        self.paper
    }
    /// How many pixels wide `pen` draws here as the model: 0 for a hairline, which every painter draws as thin as it
    /// can. [`Drawing::weigh`] sizes annotation's at the end.
    pub(crate) fn width(&self, pen: Pen) -> f32 {
        (self.weights.mm(pen, false) * sheet::DENSITY) as f32 * self.paper
    }
    /// `px` pixels of annotation, as big as the view's scale makes them.
    pub(crate) fn px(&self, px: f32) -> f32 {
        px * self.k
    }

    /// The primitives pushed since `from`, grown `k` times about pixel `about`: annotation is laid out one pixel to the
    /// pixel and made as big as its view's scale says.
    fn grow(&mut self, from: usize, about: (f32, f32)) {
        let k = self.k;
        let at = |p: &mut (f32, f32)| *p = (about.0 + (p.0 - about.0) * k, about.1 + (p.1 - about.1) * k);
        for prim in self.prims.iter_mut().skip(from).filter(|_| k != 1.0) {
            if let Prim::Text { frame, .. } = prim {
                at(&mut frame.at);
                frame.k *= k;
            }
            for p in prim.paint_mut() {
                match p {
                    Prim::Fill { rings, .. } => rings.iter_mut().flatten().for_each(at),
                    Prim::Line { pts, .. } => pts.iter_mut().for_each(at),
                    _ => {}
                }
            }
        }
    }

    /// `text` centred on `at` px, capitals `height` px tall.
    pub(crate) fn text(&mut self, text: &str, at: (f32, f32), height: f32, color: Rgb) {
        self.text_turned(text, at, height, 0.0, color);
    }

    /// What's drawn cropped to the box from pixel `lo` to `hi`, but for the primitives of the
    /// elements `keep` takes.
    pub(crate) fn crop(&mut self, lo: (f32, f32), hi: (f32, f32), keep: impl Fn(Option<Id>) -> bool) {
        let subs = self.take_subs();
        let caps = self.take_caps();
        let (prims, owners, parts) = (std::mem::take(&mut self.prims), std::mem::take(&mut self.owners), std::mem::take(&mut self.parts));
        let pens = std::mem::take(&mut self.pens);
        for (((((prim, owner), part), pen), sub), cap) in prims.into_iter().zip(owners).zip(parts).zip(pens).zip(subs).zip(caps) {
            for piece in if keep(owner) { vec![prim] } else { prim.cropped(lo, hi) } {
                self.prims.push(piece);
                self.owners.push(owner);
                self.parts.push(part);
                self.pens.push(pen);
                self.subs.push(sub);
                self.caps.push(cap);
            }
        }
    }

    /// `text` centred on `(x, y)` px, capitals `height` px tall, turned `angle` radians clockwise
    /// on screen (y runs down).
    pub(crate) fn text_turned(&mut self, text: &str, (x, y): (f32, f32), height: f32, angle: f32, color: Rgb) {
        // Only this lettering path substitutes '?' directly. Notes have their own font fallback.
        let mut shown: String = text.chars().take(40).collect();
        if shown.chars().count() < text.chars().count() {
            shown.push('…');
        }
        for ch in text.chars() {
            if self.notes.len() >= 32 {
                break;
            }
            if !font::has(ch) {
                let note =
                    format!("Drawing lettering has no glyph for «{ch}» (U+{:04X}) in «{shown}»; drawn as a question mark (?)", ch as u32);
                if !self.notes.contains(&note) {
                    self.notes.push(note);
                }
            }
        }
        let (s, c) = angle.sin_cos();
        let w = font::width(text, height);
        let part = std::mem::replace(&mut self.part, Part::Text);
        for pts in font::strokes(text, -w / 2.0, height / 2.0, height) {
            let pts = pts.into_iter().map(|(a, b)| (x + a * c - b * s, y + a * s + b * c)).collect();
            self.push(Prim::Line { pts, width: (height / 10.0).max(1.0), color, dash: None, closed: false });
        }
        self.part = part;
    }

    /// The element drawn nearest the pixel `at`, within `tol` px. Inside a fill beats lying on a
    /// line, so a grid line along a wall doesn't hide the wall; of equally near ones the last
    /// drawn, which shows on top, wins.
    pub fn pick(&self, at: (f32, f32), tol: f32) -> Option<Id> {
        self.pick_all(at, tol).first().copied()
    }

    /// Every element drawn within `tol` px of `at`, in the order [`Drawing::pick`] prefers them:
    /// what Tab cycles through.
    pub fn pick_all(&self, at: (f32, f32), tol: f32) -> Vec<Id> {
        self.pick_all_of(at, tol, false)
    }

    /// [`Drawing::pick_all`] with what links build too, by the ids the views give them: what a dimension may measure to, as
    /// Revit's measure into a link (`Reference::link`). Nothing else picks them.
    pub fn pick_all_measured(&self, at: (f32, f32), tol: f32) -> Vec<Id> {
        self.pick_all_of(at, tol, true)
    }

    fn pick_all_of(&self, at: (f32, f32), tol: f32, linked: bool) -> Vec<Id> {
        ids_of(self.pick_among(0..self.prims.len(), at, tol, linked))
    }

    /// [`Drawing::pick_all`] of a drawing that no longer changes (a window's, behind an `Arc`): through a grid of where its
    /// primitives are, made at the first pick, so a pick looks at those near `at` alone. A storey of the 100-storey tower draws
    /// 70,000 primitives, and the window picks under the pointer at every frame.
    pub fn pick_all_kept(&self, at: (f32, f32), tol: f32) -> Vec<Id> {
        ids_of(self.pick_kept(at, tol, false))
    }

    /// [`Drawing::pick_all_measured`] as [`Drawing::pick_all_kept`] picks.
    pub fn pick_all_measured_kept(&self, at: (f32, f32), tol: f32) -> Vec<Id> {
        ids_of(self.pick_kept(at, tol, true))
    }

    /// [`Drawing::pick_all_kept`] with how near the cursor each element was drawn, in drawing pixels: what a caller orders
    /// candidates by when it must not depend on the order primitives happen to be drawn in.
    pub fn pick_all_ranked_kept(&self, at: (f32, f32), tol: f32) -> Vec<(Id, f64)> {
        self.pick_kept(at, tol, false)
    }

    fn pick_kept(&self, at: (f32, f32), tol: f32, linked: bool) -> Vec<(Id, f64)> {
        let grid = self.grid.get_or_init(|| pick::Grid::of(self));
        let picked = if grid.of_len(self.prims.len()) {
            self.pick_among(grid.near(at, tol), at, tol, linked)
        } else {
            self.pick_among(0..self.prims.len(), at, tol, linked)
        };
        // Its twin, which tests hold it to: every primitive looked at.
        #[cfg(test)]
        assert_eq!(
            picked,
            self.pick_among(0..self.prims.len(), at, tol, linked),
            "a pick among the primitives near isn't a pick among all"
        );
        picked
    }

    /// [`Drawing::pick_all_of`] among primitives `among`, in the order they are drawn, each element with its distance.
    fn pick_among(&self, among: impl IntoIterator<Item = usize>, at: (f32, f32), tol: f32, linked: bool) -> Vec<(Id, f64)> {
        let p = P2(f64::from(at.0), f64::from(at.1));
        let ring = |pts: &[(f32, f32)]| -> Vec<P2> { pts.iter().map(|&(x, y)| P2(f64::from(x), f64::from(y))).collect() };
        let edges = |pts: &[P2], closed: bool| {
            let open = pts.windows(2).filter_map(|w| match w {
                [a, b] => Some(geom::dist_to_segment(p, *a, *b)),
                _ => None,
            });
            let close = match (closed, pts.first(), pts.last()) {
                (true, Some(a), Some(b)) => Some(geom::dist_to_segment(p, *b, *a)),
                _ => None,
            };
            open.chain(close).fold(f64::INFINITY, f64::min)
        };
        // Each element's nearest primitive: its distance, and how late it's drawn.
        let mut near: std::collections::BTreeMap<Id, (f64, usize)> = std::collections::BTreeMap::new();
        let prims =
            among.into_iter().filter_map(|i| Some((i, self.prims.get(i)?))).flat_map(|(i, p)| p.paint().iter().map(move |p| (i, p)));
        for (order, prim) in prims {
            let owner = self.owners.get(order).copied().flatten();
            // What a link builds is drawn and snapped to, never picked, but by a dimension; the fills that union it are no
            // element's.
            let Some(id) = owner.filter(|id| *id != crate::link::UNION && (linked || !crate::link::is_linked(*id))) else { continue };
            let d = match prim {
                Prim::Fill { rings, .. } => {
                    let rings: Vec<Vec<P2>> = rings.iter().map(|r| ring(r)).collect();
                    if rings.iter().filter(|r| geom::contains(r, p)).count() % 2 == 1 {
                        -1.0
                    } else {
                        rings.iter().map(|r| edges(r, true)).fold(f64::INFINITY, f64::min)
                    }
                }
                Prim::Line { pts, width, closed, .. } => (edges(&ring(pts), *closed) - f64::from(*width) / 2.0).max(0.0),
                Prim::Image { at, width, height, rgba, angle, full, .. } => {
                    let q = if angle.is_finite() && *angle != 0.0 {
                        let (sin, cos) = snap_sin_cos(angle.sin_cos());
                        let (mx, my) = (f64::from(at.0) + f64::from(*width) / 2.0, f64::from(at.1) + f64::from(*height) / 2.0);
                        let (dx, dy) = (p.0 - mx, p.1 - my);
                        P2(mx + dx * f64::from(cos) + dy * f64::from(sin), my - dx * f64::from(sin) + dy * f64::from(cos))
                    } else {
                        p
                    };
                    match full {
                        // A placed picture is solid: near its box is near it.
                        Some(full) if rgba.is_empty() => near_picture(q, (*at, *width, *height), full),
                        _ => drawn_near(q, (*at, *width, *height), rgba, tol),
                    }
                }
                Prim::Text { .. } => continue,
            };
            if d <= f64::from(tol) && near.get(&id).is_none_or(|&(b, _)| d <= b) {
                near.insert(id, (d, order));
            }
        }
        let mut found: Vec<(Id, (f64, usize))> = near.into_iter().collect();
        let top = |id: &Id| !self.on_top.contains(id);
        found.sort_by(|a, b| top(&a.0).cmp(&top(&b.0)).then(a.1.0.total_cmp(&b.1.0)).then(b.1.1.cmp(&a.1.1)));
        let mut out: Vec<(Id, f64)> = found.into_iter().map(|(id, (d, _))| (id, d)).collect();
        // A shared nested instance under it comes right after its host, the shallower first (a handle before the knob on it),
        // then the nearest: a click takes the host, Tab reaches it.
        let mut inside: Vec<(f64, &NestedPick)> =
            self.nested.iter().map(|n| (n.distance(p), n)).filter(|(d, _)| *d <= f64::from(tol)).collect();
        inside.sort_by(|a, b| a.1.depth.cmp(&b.1.depth).then(a.0.total_cmp(&b.0)));
        for (d, n) in inside {
            if out.iter().any(|(id, _)| *id == n.id) {
                continue;
            }
            let after = out.iter().rposition(|(id, _)| *id == n.host || self.nested.iter().any(|m| m.id == *id && m.host == n.host));
            match after {
                Some(i) => out.insert(i + 1, (n.id, d)),
                // Inside its outline, away from every line: its host still comes first.
                None => out.extend([(n.host, d), (n.id, d)]),
            }
        }
        out
    }

    /// The elements drawn wholly inside the box between pixels `a` and `b`: Revit's window
    /// selection. With `crossing`, the ones it touches too.
    pub fn in_box(&self, a: (f32, f32), b: (f32, f32), crossing: bool) -> Vec<Id> {
        let (lo, hi) = ((a.0.min(b.0), a.1.min(b.1)), (a.0.max(b.0), a.1.max(b.1)));
        let inside = |q: &(f32, f32)| (lo.0..=hi.0).contains(&q.0) && (lo.1..=hi.1).contains(&q.1);
        // Each element: whether all of it is inside, and whether any of it is.
        let mut seen: std::collections::BTreeMap<Id, (bool, bool)> = std::collections::BTreeMap::new();
        for (i, prim) in self.paint_prims() {
            let owner = self.owners.get(i).copied().flatten();
            let Some(id) = owner.filter(|id| !crate::link::is_linked(*id)) else { continue };
            let corners;
            let (rings, closed): (Vec<&[(f32, f32)]>, bool) = match prim {
                Prim::Fill { rings, .. } => (rings.iter().map(Vec::as_slice).collect(), true),
                Prim::Image { at, width, height, angle, full, .. } => {
                    corners = Prim::image_ring(*at, *width, *height, *angle, full);
                    (vec![corners.as_slice()], true)
                }
                Prim::Line { pts, closed, .. } => (vec![pts.as_slice()], *closed),
                Prim::Text { .. } => continue,
            };
            let all = rings.iter().all(|r| r.iter().all(inside));
            let any = rings.iter().any(|r| {
                let last = closed.then(|| (r.last(), r.first()));
                r.windows(2)
                    .filter_map(|w| Some((w.first()?, w.get(1)?)))
                    .chain(last.into_iter().filter_map(|(p, q)| Some((p?, q?))))
                    .any(|(p, q)| clips(*p, *q, lo, hi))
                    || r.iter().any(inside)
            });
            let e = seen.entry(id).or_insert((true, false));
            *e = (e.0 && all, e.1 || any);
        }
        seen.into_iter().filter(|(_, (all, any))| if crossing { *any } else { *all }).map(|(id, _)| id).collect()
    }
}

/// How far pixel point `p` is from the nearest pixel a picture (its corner, width and height) draws, of those within `tol`: -1
/// on one, and none where all within it are clear. A picture picks where it isn't clear: a scan's where its points are.
/// How far `p` is from where an image shows its picture, which is solid; under nothing on it.
fn near_picture(p: P2, (at, width, height): ((f32, f32), u32, u32), full: &Full) -> f64 {
    let Some([x0, y0, x1, y1]) = full.there() else { return f64::INFINITY };
    let off = |v: f64, from: f32, n: u32, a: f64, b: f64| {
        let v = v - f64::from(from);
        (a * f64::from(n) - v).max(v - b * f64::from(n))
    };
    let (dx, dy) = (off(p.0, at.0, width, x0, x1), off(p.1, at.1, height, y0, y1));
    if let Some(ring) = &full.cut {
        // The farthest it is past a side of the ring, whichever way round that goes.
        let ring: Vec<P2> =
            ring.iter().map(|(x, y)| P2(f64::from(at.0) + x * f64::from(width), f64::from(at.1) + y * f64::from(height))).collect();
        let past = ring.iter().zip(ring.iter().cycle().skip(1)).filter(|(a, b)| a.dist(**b) > 1e-6).map(|(a, b)| {
            let (u, v) = ((*b - *a).unit(), p - *a);
            u.1 * v.0 - u.0 * v.1
        });
        let way = if geom::area(&ring) < 0.0 { -1.0 } else { 1.0 };
        let past = past.map(|d| d * way).fold(f64::NEG_INFINITY, f64::max);
        if past > 0.0 {
            return past;
        }
    }
    if dx <= 0.0 && dy <= 0.0 { -1.0 } else { dx.max(0.0).hypot(dy.max(0.0)) }
}

fn drawn_near(p: P2, (at, width, height): ((f32, f32), u32, u32), rgba: &[u8], tol: f32) -> f64 {
    let (x, y) = (p.0 - f64::from(at.0), p.1 - f64::from(at.1));
    let r = f64::from(tol).ceil() + 1.0;
    let span = |v: f64, n: u32| ((v - r).floor().max(0.0) as u32, (v + r).ceil().clamp(0.0, f64::from(n)) as u32);
    let ((x0, x1), (y0, y1)) = (span(x, width), span(y, height));
    let mut best = f64::INFINITY;
    for py in y0..y1 {
        for px in x0..x1 {
            let alpha = (py as usize * width as usize + px as usize) * 4 + 3;
            if rgba.get(alpha).is_none_or(|a| *a == 0) {
                continue;
            }
            let (dx, dy) = ((x - f64::from(px) - 0.5).abs() - 0.5, (y - f64::from(py) - 0.5).abs() - 0.5);
            if dx <= 0.0 && dy <= 0.0 {
                return -1.0;
            }
            best = best.min(dx.max(0.0).hypot(dy.max(0.0)));
        }
    }
    best
}

/// The outlines of the walls and columns a plan cutting at height `z` cuts, but for those `look` hides. With `single`, a plan's
/// detail level, but for the pipes, ducts, trays and conduits it draws as one line (`routing::display`), which `routed_runs`
/// draws.
fn cut_outlines(
    m: &Model,
    elements: &[(Id, &Element)],
    z: f64,
    look: &Look,
    index: Option<&walls::Index>,
    single: Option<Detail>,
) -> Vec<(Id, Vec<P2>)> {
    use rayon::prelude::*;
    // Each joined on its own, on every core, in the order of the elements: a tower's storey joins thousands of walls.
    elements
        .par_iter()
        .filter(|(id, _)| look.shows(*id))
        .flat_map_iter(|&(id, e)| match e {
            // A curtain wall is drawn part by part: nothing fills it as a whole.
            Element::Wall(w) if crate::curtain::pattern(m, w).is_some() => Vec::new(),
            // Its outline at the cut plane: its ends as what it joins there has them, a slanted one where it has leant to, an
            // edited profile's only where that reaches the plane.
            Element::Wall(w) if m.spans(w, z) => {
                walls::plan_cut_in_phase(m, id, index, z, look.phase()).into_iter().map(|o| (id, o)).collect()
            }
            // A curb lies on the ground, which a plan sees whole whatever its cut plane: seen from above, never cut.
            Element::Curb(_) => Vec::new(),
            _ if single.is_some_and(|detail| {
                crate::runs::one_line(m, e, detail).is_some()
                    || crate::routing::preference::routed(e).is_some_and(|(c, _)| !crate::routing::display::double(c, detail))
            }) =>
            {
                Vec::new()
            }
            // Drawn as a family: what the plane cuts of its forms, as a component's.
            _ if m.is_member_family(e) => {
                let drawn = |r: &CutRing| {
                    r.vis.is_none_or(|v| single.is_none_or(|d| v.in_plan(d, r.crossed))) && r.sub.is_none_or(|k| look.shows_sub(k))
                };
                column_cut(&m.member_family_pieces(e), z, false).rings.into_iter().filter(drawn).map(|r| (id, r.ring)).collect()
            }
            // One that leans, bows or is cut its own way, where the plane passes through it.
            _ if m.is_shaped(e) => {
                let by = if shows_finish(look, e) { m.member_reach(e, look.phase()) } else { 0.0 };
                m.member_cut_at(e, z, by).into_iter().map(|r| (id, r)).collect()
            }
            // Of a stacked column or beam, the segments the plane passes through.
            _ => m
                .member_parts(e)
                .iter()
                .filter_map(|part| stands(m, id, part, index, look))
                .filter(|(_, bottom, top)| *bottom <= z && z < *top)
                .map(|(outline, ..)| (id, outline))
                .collect(),
        })
        .collect()
}

/// What a plan cutting at height `z` cuts of the columns made as families among `elements`, as [`cut_outlines`] finds the
/// others': each form the plane passes through, as its rings there (a ring with a hole, the pieces round it), but for those
/// `look` hides and the forms the plan leaves out at `detail`.
fn family_column_cuts(
    m: &Model,
    elements: &[(Id, &Element)],
    z: f64,
    look: &Look,
    detail: Detail,
    shapes: &mut PlanShapes<'_>,
) -> Vec<(Id, Vec<P2>)> {
    let mut out = Vec::new();
    for (id, e) in elements {
        let Element::Component(c) = e else { continue };
        if !m.is_column(c) || !look.shows(*id) {
            continue;
        }
        let cut = shapes.column_cut(c, z);
        let drawn = |r: &CutRing| r.vis.is_none_or(|v| v.in_plan(detail, r.crossed)) && r.sub.is_none_or(|k| look.shows_sub(k));
        out.extend(cut.rings.into_iter().filter(drawn).map(|r| (*id, r.ring)));
    }
    out
}

/// What a plan cutting a column made as a family draws of it, from its pieces: kept with its shape
/// ([`crate::component_geometry::Components::column_cut`]), so a plan drawn again works out no column's again.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ColumnCut {
    /// The rings the plane cuts, each round what it encloses.
    pub(crate) rings: Vec<CutRing>,
    /// What is seen under the plane, by piece: its outline and the holes in it. A piece wholly under it that no project cut
    /// has changed is seen as it is, and isn't here.
    pub(crate) under: Vec<(usize, Vec<P2>, Vec<Vec<P2>>)>,
}

/// A ring a plan cuts of a piece.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CutRing {
    pub(crate) ring: Vec<P2>,
    /// Its piece's Visibility Settings, and whether the plane passes through it rather than along its foot.
    pub(crate) vis: Option<crate::family::Visibility>,
    pub(crate) crossed: bool,
    /// The subcategory its form is drawn in, where it names one.
    pub(crate) sub: Option<&'static str>,
}

/// What a plan cutting `pieces` at height `z` draws of them: the forms the plane passes through as their rings there, and of
/// each the part under it that stands out from the cut (a base wider than its shaft). `cut_by_project` where the project's
/// voids cut them, so an outline says less than its triangles do.
pub(crate) fn column_cut(pieces: &[crate::family::Piece], z: f64, cut_by_project: bool) -> ColumnCut {
    let mut out = ColumnCut::default();
    for (i, p) in pieces.iter().enumerate().filter(|(_, p)| p.bottom <= z) {
        let through = z < p.top;
        if !through && !cut_by_project {
            continue;
        }
        let mut facets: Vec<(Id, Vec<P2>)> =
            p.tris.iter().map(|t| (0, under_plane(t, z))).filter(|(_, r)| r.len() >= 3 && geom::area(r) > 1e-9).collect();
        let rises = !facets.is_empty();
        if through {
            for mut ring in crate::family::views::plan_cut(&p.tris, z) {
                let area = geom::area(&ring);
                if area < 0.0 {
                    ring.reverse();
                }
                if rises {
                    facets.push((0, ring.clone()));
                }
                if area.abs() > 1e-6 {
                    out.rings.push(CutRing { ring, vis: p.vis, crossed: p.bottom < z, sub: p.sub });
                }
            }
        }
        // Where nothing under the cut faces up, the cut is all there is to see.
        if rises && p.bottom < z {
            out.under.extend(projected_rings(&facets).into_iter().map(|(outline, holes)| (i, outline, holes)));
        }
    }
    out
}

/// A column's `pieces`, where it stands, as a plan cutting at height `z` sees them under the cut `cut`: those `shown` keeps.
fn under_column_cut(
    pieces: &[crate::family::Piece],
    cut: &ColumnCut,
    z: f64,
    cut_by_project: bool,
    shown: impl Fn(&crate::family::Piece) -> bool,
) -> Vec<crate::family::Piece> {
    let mut out = Vec::new();
    for (i, p) in pieces.iter().enumerate().filter(|(_, p)| p.bottom < z && shown(p)) {
        if p.top <= z && !cut_by_project {
            out.push(p.clone());
            continue;
        }
        out.extend(cut.under.iter().filter(|(of, ..)| *of == i).map(|(_, outline, holes)| crate::family::Piece {
            outline: outline.clone(),
            holes: holes.clone(),
            top: p.top.min(z),
            ..p.clone()
        }));
    }
    out
}

/// What of triangle `t` is under height `z`, seen from above.
fn under_plane(t: &[[f64; 3]; 3], z: f64) -> Vec<P2> {
    let mut out = Vec::with_capacity(4);
    for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
        if a[2] <= z {
            out.push(P2(a[0], a[1]));
        }
        if (a[2] <= z) != (b[2] <= z) {
            let k = (z - a[2]) / (b[2] - a[2]);
            out.push(P2(a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k));
        }
    }
    out
}

/// `facets`, polygons in plan facing up, as the outlines of all they cover together, each with the holes in it.
fn projected_rings(facets: &[(Id, Vec<P2>)]) -> Vec<(Vec<P2>, Vec<Vec<P2>>)> {
    let edges = union_edges(facets, 1e-5, None, &|_| true);
    let segs = edges.iter().flat_map(|(_, runs)| runs).flat_map(|r| r.windows(2).map(|p| (p[0], p[1]))).collect::<Vec<_>>();
    let rings: Vec<_> = geom::faces(&segs, 1e-4).into_iter().filter(|r| geom::area(r) > 0.0).collect();
    let depth: Vec<_> =
        rings.iter().map(|r| rings.iter().filter(|h| geom::area(h) > geom::area(r) && geom::contains(h, r[0])).count()).collect();
    rings
        .iter()
        .enumerate()
        .filter(|(i, _)| depth[*i].is_multiple_of(2))
        .map(|(i, r)| {
            let holes = rings
                .iter()
                .enumerate()
                .filter(|(j, h)| depth[*j] == depth[i] + 1 && geom::contains(r, h[0]))
                .map(|(_, h)| h.clone())
                .collect();
            (r.clone(), holes)
        })
        .collect()
}

/// Where a framing system starts: the corner its grips gave it, else its outline's first point, else its plan point. Drawn as
/// the small faint cross that marks its own origin, as the project's origins are marked.
fn system_origin(sys: &crate::model::FramingSystem) -> Option<P2> {
    sys.envelope
        .map(|[lo, _]| P2(lo[0], lo[1]))
        .or_else(|| sys.outline.as_ref().and_then(|o| o.first().copied()))
        .or_else(|| sys.at.map(|[x, y]| P2(x, y)))
}

/// A framing system's plan contour and whether it closes: its `envelope`, its `outline`, its host's outline, its path or the
/// box round its members. A system with none of these has no contour yet and is not drawn.
fn system_outline(m: &Model, sys: &crate::model::FramingSystem, index: Option<&walls::Index>) -> (Vec<P2>, bool) {
    if let Some([lo, hi]) = sys.envelope {
        let (x0, y0) = (lo[0], lo[1]);
        let (x1, y1) = (hi[0], hi[1]);
        return (vec![P2(x0, y0), P2(x1, y0), P2(x1, y1), P2(x0, y1)], true);
    }
    if let Some(outline) = &sys.outline
        && outline.len() >= 3
    {
        return (outline.clone(), true);
    }
    if let Some(host) = sys.host.and_then(|g| m.elements.id(g)) {
        match m.elements.get(host) {
            Some(Element::Wall(_)) => return (walls::outline_in(m, host, index), true),
            Some(Element::Floor(f)) => return (f.boundary.clone(), true),
            Some(Element::Roof(r)) => return (m.roof_outline(r), true),
            Some(Element::Ceiling(c)) => return (c.boundary.clone(), true),
            _ => {}
        }
    }
    if let Some([a, b]) = sys.path {
        return (vec![a, b], false);
    }
    let mut pts = Vec::new();
    for g in &sys.members {
        match m.elements.get(*g) {
            Some(Element::FramingMember(mb)) => pts.extend(mb.corners().iter().map(|p| P2(p[0], p[1]))),
            Some(Element::Beam(r)) => pts.extend([r.start, r.end]),
            _ => {}
        }
    }
    if pts.len() >= 3 {
        let hull = geom::hull(pts);
        if hull.len() >= 3 {
            return (hull, true);
        }
    }
    // A system with no contour yet — none drawn, no host, no members — has no dashed box to show: its contour is still to be
    // drawn, as when it is made. Its Properties and the Project Browser still select it.
    (Vec::new(), false)
}

/// What a column (a structural one, a footing) or a run (a beam, a strip footing) `id` of `e` takes in plan, and the
/// heights it reaches: its outline, its bottom and its top. A run's outline is its joined one, through `index`, as a
/// wall's is in a plan.
/// Of a stacked one's part, the segment's own; its finish is left out where the view hides that.
fn stands(m: &Model, id: Id, e: &Element, index: Option<&walls::Index>, look: &Look) -> Option<(Vec<P2>, f64, f64)> {
    let phase = look.phase();
    let finished = shows_finish(look, e);
    if m.is_shaped(e) {
        let (bottom, top) = m.member_heights(e)?;
        return Some((m.member_footprint(e, if finished { m.member_reach(e, phase) } else { 0.0 }), bottom, top));
    }
    if e.column().is_some() {
        let (bottom, top) = m.column_span(e);
        // A clad column stands by its finished face in the view's phase.
        return Some((if finished { m.column_finished_outline(e, phase) } else { m.column_outline(e) }, bottom, top));
    }
    let g = m.run_geom(e)?;
    let (bottom, top) = g.z_span();
    if matches!(e, Element::Beam(_)) && finished && m.member_clad(e, phase) {
        let bottom = bottom - m.member_side_thickness(e, phase, crate::model::MemberSide::Bottom);
        let top = top + m.member_side_thickness(e, phase, crate::model::MemberSide::Top);
        return Some((m.beam_finished_footprint(e, phase), bottom, top));
    }
    let part = e.run().is_some_and(|r| r.segment.is_some());
    Some((if part { crate::runs::part_outline(m, id, e, index) } else { crate::runs::outline_in(m, id, index) }, bottom, top))
}

/// Whether `look` draws the finish round column or beam `e`: Columns > Column Finish, Beams > Beam Finish.
fn shows_finish(look: &Look, e: &Element) -> bool {
    crate::graphics::member_finish_key(e.category()).is_none_or(|k| look.shows_sub(k))
}

/// The walls and columns a plan sees below its cut plane, down to its view depth: their outlines,
/// and their tops; but for those `look` hides. With `drawn`, the level of detail the plan is drawn at, but for what it draws
/// apart: pipes, ducts, trays and conduits (`routed_runs`), and what is one line there ([`crate::runs::one_line`]).
fn seen_below(
    m: &Model,
    elements: &[(Id, &Element)],
    level: Guid,
    r: &PlanRange,
    look: &Look,
    index: Option<&walls::Index>,
    drawn: Option<Detail>,
) -> Vec<(Id, Vec<P2>, f64)> {
    use rayon::prelude::*;
    // Each joined on its own, on every core, in the order of the elements.
    elements
        .par_iter()
        .filter(|(id, _)| look.shows(*id))
        .filter(|(_, e)| {
            drawn.is_none_or(|detail| crate::routing::preference::routed(e).is_none() && crate::runs::one_line(m, e, detail).is_none())
        })
        // The segments of a stacked one that end under the cut are seen, whatever stands on them.
        .flat_map_iter(|&(id, e)| m.member_parts(e).into_iter().map(move |part| (id, part)))
        .filter_map(|(id, part)| {
            let e: &Element = &part;
            // A footing or a run hangs under the level it is drawn on, its top flush with the view's bottom: that is seen.
            let flush = if matches!(e, Element::Footing(_) | crate::model::run_arm!(_)) { TOL } else { 0.0 };
            let (outline, top) = match e {
                Element::Wall(w) if crate::curtain::pattern(m, w).is_some() => return None,
                Element::Wall(w) => {
                    let top = m.top_z(w);
                    // Joining a wall scans its neighbours. Reject other storeys before
                    // building their outlines; a plan only needs walls in its depth range.
                    if !(r.depth < top && top <= r.cut) {
                        return None;
                    }
                    (walls::outline_in(m, id, index), top)
                }
                // A curb is seen with the ground it edges, which its level's plan draws whole however high or low it lies. One with
                // a line of its own: its outer outline, what is inside it drawn from its pieces.
                Element::Curb(x) => {
                    if !curb_shows(m, e, x, level, r) {
                        return None;
                    }
                    if let Some(b) = crate::site::curb::Swept::of(m, e) {
                        return Some((id, b.rings().into_iter().next()?, b.z_span().1));
                    }
                    let (outline, _, top) = stands(m, id, e, index, look)?;
                    return Some((id, outline, top));
                }
                _ if e.run().is_some() => {
                    let top = m.run_geom(e)?.z_span().1;
                    // Joining a run scans its neighbours too: reject what the plan doesn't see first.
                    if !(r.depth - flush < top && top <= r.cut) {
                        return None;
                    }
                    let (outline, _, top) = stands(m, id, e, index, look)?;
                    (outline, top)
                }
                _ => {
                    let (outline, _, top) = stands(m, id, e, index, look)?;
                    (outline, top)
                }
            };
            (r.depth - flush < top && top <= r.cut).then_some((id, outline, top))
        })
        .collect()
}

/// Component forms and model lines within the window and view range, and the symbols of the plan's level.
fn plan_components(m: &Model, level: Guid, r: &PlanRange, up: bool, near: Option<[f64; 4]>, among: bool) -> component_index::Candidates {
    let query = component_index::Query {
        window: near,
        heights: (!up).then_some([r.depth, r.cut.max(r.top)]),
        level: Some(level),
        cut: Some(r.cut),
    };
    #[cfg(test)]
    if !among {
        return component_index::scan(m, query);
    }
    let _ = among;
    component_index::candidates(m, query)
}

/// The elements a plan's passes can draw for, in order of id.
fn plan_elements<'a>(
    m: &'a Model,
    key: Guid,
    level: Guid,
    r: &PlanRange,
    up: bool,
    components: &component_index::Candidates,
    near: Option<[f64; 4]>,
) -> Vec<(Id, &'a Element)> {
    if up {
        let all = m.elements.iter().filter(|(id, e)| !matches!(e, Element::Component(_)) || components.contains_key(id));
        return near_only(m, key, all.map(|(id, e)| (*id, e)).collect(), near);
    }
    let found = plan_candidates(m, key, level, r, components, near);
    // Where its tags stand is asked of each below and again as it draws: found here, with one look at the rooms.
    m.place_tags(found.iter().filter_map(|id| match m.elements.get(*id) {
        Some(Element::Tag(t)) => Some(t),
        _ => None,
    }));
    let candidates = near_only(m, key, found.iter().filter_map(|id| Some((*id, m.elements.get(*id)?))).collect(), near);
    let shown = plan_filter(m, key, level, r, components, candidates.into_iter());
    #[cfg(test)]
    if !WITHOUT_PLAN_TWIN.with(std::cell::Cell::get) {
        let all = near_only(m, key, m.elements.iter().map(|(id, e)| (*id, e)).collect(), near);
        let every = plan_filter(m, key, level, r, components, all.into_iter());
        assert!(
            every.iter().map(|(id, _)| id).eq(shown.iter().map(|(id, _)| id)),
            "a plan's candidates aren't every element its passes can draw for"
        );
    }
    shown
}

/// The elements that may show in plan `key` of `level`, range `r`, by id: every one that does, and others. From the
/// lookup: walls, doors, windows, columns, runs and annotation. The component index supplies the component ids.
fn plan_candidates(
    m: &Model,
    key: Guid,
    level: Guid,
    r: &PlanRange,
    components: &component_index::Candidates,
    near: Option<[f64; 4]>,
) -> std::collections::BTreeSet<Id> {
    let lookup = m.lookup();
    // Every height a plan asks of an element, a hair over and under.
    let lo = r.depth.min(r.cut).min(r.top) - TOL - 1.0;
    let hi = r.cut.max(r.top).max(r.depth) + 1.0;
    let mut out: std::collections::BTreeSet<Id> = lookup.other().collect();
    // Near a view, the walls of the tiles there: a wall's tiles are its location line's, which its box ([`plan_box`]) grows
    // by its thickness.
    let walls = match near {
        Some(b) => {
            let thickest = m.types.wall.values().map(|t| t.thickness.abs()).filter(|t| t.is_finite()).fold(0.0, f64::max);
            // A band either way, as `walls_between` takes.
            let band = crate::derived::BAND;
            lookup.walls_near_at(&[(b, lo - band, hi + band)], thickest + 1.0)
        }
        None => lookup.walls_between(lo, hi),
    };
    for wall in walls {
        out.insert(wall);
        let g = m.guid(wall);
        out.extend(lookup.referrers(&g).filter(|id| matches!(m.elements.get(*id), Some(Element::Door(_) | Element::Window(_)))));
    }
    for (group, one) in lookup.groups() {
        let found = match (group, m.elements.get(one)) {
            (crate::derived::Group::Column { .. }, _) => continue,
            (crate::derived::Group::Run { .. }, Some(e)) => match m.run_type(e) {
                Some(t) => {
                    let grow = 2.0 * m.run_type_reach(t) + 1.0;
                    lookup.group_between(group, lo - grow, hi + grow)
                }
                None => lookup.group_between(group, f64::NAN, f64::NAN),
            },
            _ => lookup.group_between(group, f64::NAN, f64::NAN),
        };
        out.extend(found);
    }
    let parent = match m.elements.get(key) {
        Some(Element::PlanView(crate::model::PlanView { parent, .. })) => *parent,
        _ => None,
    };
    for g in std::iter::once(key).chain(parent).chain((key != level).then_some(level)) {
        out.extend(lookup.referrers(&g).filter(|id| !matches!(m.elements.get(*id), Some(Element::Component(_)))));
    }
    out.extend(components.keys().copied());
    out.extend(tags_of_level(m, &lookup, level));
    out.extend(lookup.columns_between(lo, hi));
    out.extend(lookup.rare("framingsystem"));
    // The fittings of the pipes that follow the ground, which show with them at any depth.
    let buried: Vec<Id> = out.iter().copied().filter(|id| m.elements.get(*id).is_some_and(crate::irrigation::follow::follows)).collect();
    for id in buried {
        out.extend(lookup.referrers(&m.guid(id)).filter(|f| matches!(m.elements.get(*f), Some(Element::Component(_)))));
    }
    out
}

/// The tags that may be in plan `key` of `level` and name no plan view, by id: those of what is of the level
/// (`Model::level_of`), what points at it, the doors and windows in its walls, the railings on its stairs and ramps, and
/// the annotation in its plan views; and those that name the level's own plan, of what stands through it from another.
pub(crate) fn tags_of_level(m: &Model, lookup: &crate::derived::Lookup, level: Guid) -> std::collections::BTreeSet<Id> {
    // Kept with the model for the state of its elements: a plan asks at each draw, a snap at each move of the pointer.
    let kept = m.derived.level_tags(&m.elements, level, || find_tags_of_level(m, lookup, level));
    #[cfg(test)]
    assert_eq!(*kept, find_tags_of_level(m, lookup, level), "the kept tags of a level aren't those found again");
    (*kept).clone()
}

/// [`tags_of_level`] found.
fn find_tags_of_level(m: &Model, lookup: &crate::derived::Lookup, level: Guid) -> std::collections::BTreeSet<Id> {
    let mut hosts: Vec<Id> = lookup.referrers(&level).collect();
    let (mut more, mut here) = (Vec::new(), Vec::new());
    for &id in &hosts {
        if matches!(m.elements.get(id), Some(Element::Tag(t)) if t.view == Some(level)) {
            here.push(id);
        }
        if matches!(m.elements.get(id), Some(Element::Wall(_) | Element::Stair(_) | Element::Ramp(_) | Element::PlanView(_))) {
            more.extend(lookup.referrers(&m.guid(id)));
        }
    }
    hosts.extend(more);
    // A materialized member has no level reference. Resolve its level only when it has a plan tag,
    // so a framing system with thousands of untagged members needs no height lookups.
    hosts.extend(lookup.rare("structuralframing").filter(|id| {
        lookup.referrers(&m.guid(*id)).any(|t| matches!(m.elements.get(t), Some(Element::Tag(t)) if t.view.is_none()))
            && m.elements.get(*id).and_then(|e| m.level_of(e)) == Some(level)
    }));
    hosts
        .into_iter()
        .flat_map(|h| lookup.referrers(&m.guid(h)).collect::<Vec<_>>())
        .filter(|id| matches!(m.elements.get(*id), Some(Element::Tag(t)) if t.view.is_none()))
        .chain(here)
        .collect()
}

/// Whether a placed model line reaches the depth and cut planes of this plan.
fn model_line_in_plan([a, b]: [[f64; 3]; 2], r: &PlanRange) -> bool {
    a[2].min(b[2]) <= r.cut + TOL && a[2].max(b[2]) >= r.depth - TOL
}

/// Whether a plan of `level`, range `r`, shows curb `e`, its run `x`: on its own level's, at any height, as the ground it
/// edges; on another's, where that one's range reaches it.
fn curb_shows(m: &Model, e: &Element, x: &crate::model::Run, level: Guid, r: &PlanRange) -> bool {
    x.level == level
        || crate::site::curb::Swept::of(m, e)
            .map(|b| b.z_span())
            .or_else(|| m.run_geom(e).map(|g| g.z_span()))
            .is_none_or(|(bottom, top)| r.zone(bottom, top).is_some_and(|z| z != Zone::Above))
}

/// How low and how high truss `id` reaches; none where it can't be worked out.
fn truss_heights(m: &Model, id: Id) -> Option<(f64, f64)> {
    crate::truss::worked(m, id)?.as_ref().as_ref().ok().map(crate::truss::Laid::heights)
}

/// Whether a plan of `level`, range `r`, shows truss `id`: its own level's at any height, as a framing plan has it; another's
/// where it bears under the top of its range. One that sits right on that, only its tails reaching below, is the plan's over it.
fn truss_shows(m: &Model, id: Id, t: &crate::truss::Truss, level: Guid, r: &PlanRange) -> bool {
    t.level == level || crate::truss::bearing(m, t) < r.top - TOL && truss_heights(m, id).is_some_and(|(_, top)| top > r.depth - TOL)
}

/// Truss `id`, each of its run, in a plan of range `range`. One that can't be worked out is its line alone, so it is still there to pick.
fn truss(d: &mut Drawing, m: &Model, id: Id, t: &crate::truss::Truss, range: &PlanRange, covers: impl Fn(Id) -> bool) {
    d.drawing(Some(id));
    d.owner = Some(id);
    let worked = crate::truss::worked(m, id);
    let (Some(ty), Some(Ok(laid))) = (m.types.truss.get(&t.type_name), worked.as_deref()) else {
        d.dashed(&[t.start, t.end], BY_CATEGORY, INK, false);
        return;
    };
    let hidden = laid.heights().0 > range.cut || t.attach_top.and_then(|g| m.elements.id(g)).is_some_and(covers);
    let line = |d: &mut Drawing, pts: &[P2], closed: bool| {
        if hidden { d.dashed(pts, BY_CATEGORY, INK, closed) } else { d.line(pts, BY_CATEGORY, INK, closed) }
    };
    if d.detail == Detail::Fine {
        for ring in laid.places.iter().flat_map(|p| crate::truss::plan(ty, &p.truss, &p.shape)) {
            line(d, &ring, true);
        }
        return;
    }
    for p in &laid.places {
        for stick in crate::truss::sticks(ty, &p.truss, &p.shape) {
            line(d, &stick, false);
        }
        truss_ticks(d, &p.truss, BY_CATEGORY);
    }
}

/// A tick across `t` at each bearing: the drawing's own, as big whatever its scale.
fn truss_ticks(d: &mut Drawing, t: &crate::truss::Truss, pen: Pen) {
    let n = d.view.px(t.at(0.0, 1.0));
    let o = d.view.px(t.start);
    let across = P2(f64::from(n.0 - o.0), f64::from(n.1 - o.1)).unit();
    if !across.is_finite() {
        return;
    }
    let arm = P2(across.0 * 4.0, across.1 * 4.0);
    for end in [t.start, t.end] {
        let (x, y) = d.view.px(end);
        let from = d.prims.len();
        let (dx, dy) = (arm.0 as f32, arm.1 as f32);
        d.stroke(vec![(x - dx, y - dy), (x + dx, y + dy)], pen, INK, None, false);
        d.grow(from, (x, y));
    }
}

/// Of `candidates`, those that may show in plan `key` of `level`, range `r`.
fn plan_filter<'a>(
    m: &'a Model,
    key: Guid,
    level: Guid,
    r: &PlanRange,
    components: &component_index::Candidates,
    candidates: impl Iterator<Item = (Id, &'a Element)>,
) -> Vec<(Id, &'a Element)> {
    // What reaches from the view depth (and a hair under it: a footing's or a run's top flush with it) to the range's top.
    let reaches = |bottom: f64, top: f64| bottom <= r.top && top > r.depth - TOL;
    let area_set = crate::areas::set_shown(m, key);
    candidates
        .filter(|(id, e)| match e {
            Element::Wall(w) => m.base_z(w) <= r.cut && m.top_z(w) > r.depth - TOL,
            Element::Door(o) | Element::Window(o) => m.wall(o.host).is_some_and(|w| m.spans(w, r.cut)),
            Element::Component(_) => components.contains_key(id),
            Element::Room(x) => x.level == level,
            Element::RoomSeparator(x) => x.level == level,
            // An area plan's own: the areas of its set, and what bounds them.
            Element::Area(a) => a.level == level && area_set.is_some() && a.set(m) == area_set,
            Element::AreaLine(l) => l.level == level && area_set == Some(l.set.as_str()),
            Element::PropertyLine(pl) => pl.level == level,
            Element::PlantingArea(a) => a.level == level,
            Element::Hedge(h) => h.level == level,
            Element::Creeper(x) => x.level == level,
            Element::Rebar(_) => m.level_of(e) == Some(level),
            Element::Ceiling(_) => false,
            // A 3D view's own dimension shows in no plan, and a part in no view.
            Element::Dimension3D(_) | Element::Part(_) => false,
            Element::Text(_)
            | Element::Annotation(_)
            | Element::Table(_)
            | Element::GraphicLegend(_)
            | Element::DetailLine(_)
            | Element::FilledRegion(_)
            | Element::Dimension(_)
            | Element::Tag(_)
            | Element::Spot(_)
            | Element::NorthArrow(_)
            | Element::DetailGroup(_)
            | Element::RepeatingDetail(_) => m.annotation_in(e, key, false),
            // A model group draws nothing of its own: its members are drawn as themselves.
            Element::ModelGroup(_) => false,
            Element::Truss(t) => truss_shows(m, *id, t, level, r),
            Element::FramingMember(mb) => reaches(mb.start[2].min(mb.end[2]), mb.start[2].max(mb.end[2])),
            _ if e.column().is_some() => {
                let (bottom, top) = m.column_span(e);
                reaches(bottom, top)
            }
            // A curb shows with the ground: on its own level's plan at any height, on another's where its range reaches it.
            Element::Curb(x) => curb_shows(m, e, x, level, r),
            // A pipe that follows the ground shows at any height, but under the ground of a storey over this one's range.
            _ if e.run().is_some_and(|x| x.follow.is_some()) => m.run_geom(e).is_none_or(|g| g.z_span().0 <= r.top),
            _ if e.run().is_some() => m.run_geom(e).is_none_or(|g| {
                let (bottom, top) = g.z_span();
                reaches(bottom, top)
            }),
            _ => true,
        })
        .collect()
}

/// Those of elements `ids` that floor plan `key` shows: by its view range, its graphics and its crop, without drawing it. What a tag may
/// name there.
pub(crate) fn shown_among(m: &Model, key: impl Key, ids: impl IntoIterator<Item = Id>) -> std::collections::BTreeSet<Id> {
    let key = m.guid(key);
    let level = m.plan_level(key).map_or(key, |l| m.guid(l));
    let look = Look::of(m, key);
    let crop = Crop::of(m, key);
    let inside = |id: Id| crop.is_none_or(|c| m.anchor(id).is_none_or(|p| c.inside(p)));
    let range = plan_range_of(m, key, level, false);
    let asked = ids.into_iter().filter(|id| look.shows(*id) && inside(*id)).filter_map(|id| Some((id, m.elements.get(id)?)));
    let components = plan_components(m, level, &range, false, None, true);
    plan_filter(m, key, level, &range, &components, asked).into_iter().map(|(id, _)| id).collect()
}

/// The elements plan `key` shows (its reflected ceiling plan, `up`): what a schedule that lists only what plans show lists.
///
/// The plan says it itself: its own passes draw the elements, cropped as the plan is, and what they leave ink of is shown, so
/// its range, its graphics, its filters, its phase and its detail level all count, and a door in a tall wall shows on the floor
/// whose cut plane reaches it and not on its wall's others. Not a pixel is asked for: what something else covers shows still.
/// A room shows where any of its area is, wherever its label stands. Annotation and what links build are left out. Kept with
/// the model for the state of its elements.
pub(crate) fn shown_in_plan(m: &Model, key: impl Key, up: bool) -> std::sync::Arc<std::collections::BTreeSet<Id>> {
    let key = m.guid(key);
    m.derived.plan_list(&m.elements, (key, up), || find_shown_in_plan(m, key, up))
}

/// [`shown_in_plan`] found.
fn find_shown_in_plan(m: &Model, key: Guid, up: bool) -> std::collections::BTreeSet<Id> {
    let Some(level) = m.plan_level(key).map(|l| m.guid(l)) else { return Default::default() };
    let n = scale_of(m, key);
    let Some(view) = sheet::framing(m, key, if n.is_finite() && n > 0.0 { n } else { 100.0 }) else { return Default::default() };
    // The crop's corners stand square in the view, which is turned with its scope box.
    let crop = Crop::of(m, key).filter(|_| !up);
    let near = crop.map(|c| {
        c.corners().iter().fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |b, p| {
            [b[0].min(p.0), b[1].min(p.1), b[2].max(p.0), b[3].max(p.1)]
        })
    });
    let look = Look::of(m, key);
    let range = plan_range_of(m, key, level, up);
    let components = plan_components(m, level, &range, up, near, true);
    let elements = plan_elements(m, key, level, &range, up, &components, near);
    let (mut rooms, mut bars, mut only) = (Vec::new(), Vec::new(), std::collections::HashSet::new());
    for &(id, e) in elements.iter().filter(|(id, _)| look.shows(*id) && !crate::link::is_linked(*id)) {
        match e {
            // A room by its area, not by its label; a bar by itself, where the plan draws one of those that lie together.
            Element::Room(r) if !up => rooms.push((id, r)),
            Element::Rebar(rb) if !up => bars.push((id, rb)),
            Element::Room(_) | Element::Rebar(_) => {}
            _ if annotates(m, Some(id)) => {}
            _ => {
                only.insert(id);
            }
        }
    }
    let redraw = Redraw { components: &components, elements, only, outlines: Vec::new(), coloured: false, under: false, base: None };
    let raw = plan_raw(m, key, view, up, 1.0, n, true, near, Some(redraw));
    let mut d = raw.d;
    let found = crate::rooms::Rooms::new(m);
    for (id, r) in rooms.into_iter().filter(|(_, r)| r.level == level) {
        let region = match &r.kept {
            Some(k) => k.at(m.room_area).cloned(),
            None => found.loop_at(r.level, m.room_area, r.point).filter(|g| found.before(r, g).is_none()),
        };
        d.owner = Some(id);
        match region {
            Some(g) => d.fill(&std::iter::once(g.outer.clone()).chain(g.holes.iter().cloned()).collect::<Vec<_>>(), INK),
            // One not enclosed has no area: where it was placed.
            None => d.line(&[r.point, r.point], Pen::FINE, INK, false),
        }
    }
    for (id, rb) in bars {
        let lowest = rb.path.iter().map(|p| m.elevation(level) + p[2]).fold(f64::INFINITY, f64::min);
        if lowest <= range.top {
            d.owner = Some(id);
            d.line(&rb.path.iter().map(|p| P2(p[0], p[1])).collect::<Vec<_>>(), Pen::FINE, INK, false);
        }
    }
    d.owner = None;
    let nested = std::mem::take(&mut d.nested);
    if let Some(c) = crop {
        let px = c.corners().map(|p| d.view.px(p));
        let lo = px.iter().fold((f32::INFINITY, f32::INFINITY), |a, p| (a.0.min(p.0), a.1.min(p.1)));
        let hi = px.iter().fold((f32::NEG_INFINITY, f32::NEG_INFINITY), |a, p| (a.0.max(p.0), a.1.max(p.1)));
        d.crop(lo, hi, |_| false);
    }
    let mut out: std::collections::BTreeSet<Id> = d.owners.into_iter().flatten().filter(|id| m.elements.contains_key(id)).collect();
    // A shared nested instance shows with its host.
    out.extend(nested.into_iter().filter(|n| out.contains(&n.host)).map(|n| n.id).collect::<Vec<_>>());
    out
}

/// The cut outlines `look` fills in the same colour, together, so no seam shows where two fills
/// meet: each colour, and the outlines it fills.
fn cut_unions(look: &Look, outlines: impl Iterator<Item = (Id, Vec<P2>)>) -> Vec<(Rgb, Vec<Vec<P2>>)> {
    let mut unions: Vec<(Rgb, Vec<Vec<P2>>)> = Vec::new();
    for (id, o) in outlines {
        let color = look.cut_fill(id, POCHE);
        match unions.iter_mut().find(|(c, _)| *c == color) {
            Some((_, rings)) => rings.push(o),
            None => unions.push((color, vec![o])),
        }
    }
    unions
}

/// A curtain wall a plan draws, with its layout.
type CurtainInPlan<'a> = (Id, &'a crate::model::Wall, crate::curtain::Layout);

/// The curtain walls among `elements` (those that may show in the plan) and `shown` the view's range reaches.
fn curtains_in_plan<'a>(
    m: &'a Model,
    elements: &[(Id, &'a Element)],
    range: &PlanRange,
    shown: impl Fn(Id) -> bool,
) -> Vec<CurtainInPlan<'a>> {
    let reached = |w: &crate::model::Wall| range.depth < m.own_top(w) && m.own_base(w) <= range.cut;
    elements
        .iter()
        .filter_map(|&(id, e)| match e {
            Element::Wall(w) if shown(id) && crate::curtain::pattern(m, w).is_some() && reached(w) => {
                Some((id, w, crate::curtain::layout(m, w)))
            }
            _ => None,
        })
        .collect()
}

/// A curtain wall in a plan, in two passes, as the rest of a plan is. With `seen`, what stands under the cut plane as seen from
/// above, each place once however many parts stand there: every wall's goes before any wall's cut, so what the plan cuts hides it,
/// whichever wall holds either (a corner mullion stands on one of its two walls, over the mitre of both). Without, the mullions the
/// cut plane passes through filled and inked, and the panels it passes through thin (at coarse detail, a line down their middle).
fn curtain_plan(d: &mut Drawing, m: &Model, look: &Look, wall: &CurtainInPlan, range: &PlanRange, seen: bool) {
    use crate::curtain::{self, PartKind};
    let (id, l) = (wall.0, &wall.2);
    // Its parts stand on its grid's surface: a curved wall's chords, a slanted wall's slope.
    let f = &l.surface;
    // A part's corners in the model, `[along, across, up]` from its centre in its own axes.
    let corners = |p: &curtain::Part, size: [f64; 3]| -> [[f64; 3]; 8] {
        let [along, up, across] = p.centre;
        let [da, dz, dc] = size.map(|x| x / 2.0);
        let (ax, o) = (f.axes(along, p.turn), f.at(along, up, across));
        let at = |x: f64, y: f64, z: f64| std::array::from_fn(|k| o[k] + ax[0][k] * x + ax[1][k] * y + ax[2][k] * z);
        [
            at(-da, -dc, -dz),
            at(da, -dc, -dz),
            at(da, dc, -dz),
            at(-da, dc, -dz),
            at(-da, -dc, dz),
            at(da, -dc, dz),
            at(da, dc, dz),
            at(-da, dc, dz),
        ]
    };
    // How high a part reaches in the model, from its lowest corner to its highest.
    let span = |p: &curtain::Part, size: [f64; 3]| {
        corners(p, size).iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), c| (lo.min(c[2]), hi.max(c[2])))
    };
    // A part drawn from its triangles (a shaped wall's cut part, a profiled mullion): where the cut plane passes through its
    // own faces, or seen below it, its middle; each ring of it, a profile's holes too.
    let slices = |p: &curtain::Part, s: &curtain::Shape| -> Vec<Vec<P2>> {
        let [along, up, across] = p.centre;
        let (ax, o) = (f.axes(along, p.turn), f.at(along, up, across));
        let world = |c: [f64; 3]| std::array::from_fn(|k| o[k] + ax[0][k] * c[0] + ax[1][k] * c[1] + ax[2][k] * c[2]);
        let tris: Vec<[[f64; 3]; 3]> = s.tris().into_iter().map(|t| t.map(world)).collect();
        let (lo, hi) = tris.iter().flatten().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), q| (lo.min(q[2]), hi.max(q[2])));
        let z = if lo <= range.cut && range.cut < hi { range.cut } else { (lo + hi) / 2.0 };
        view3d::level_slice(&tris, z)
    };
    let ring = |p: &curtain::Part, s: &curtain::Shape| -> Vec<P2> {
        if s.plan.is_some() {
            return p.corners(s).iter().map(|q| f.at(q[0], 0.0, q[1])).map(|c| P2(c[0], c[1])).collect();
        }
        if s.face.is_some() || s.profile.is_some() {
            return slices(p, s).into_iter().max_by_key(Vec::len).unwrap_or_default();
        }
        let c = corners(p, s.size);
        if f.leans() {
            // Tilted: where the cut plane passes through it, or seen below the plane, its middle.
            let (lo, hi) = span(p, s.size);
            let z = if lo <= range.cut && range.cut < hi { range.cut } else { (lo + hi) / 2.0 };
            let faces: [[usize; 4]; 6] = [[0, 1, 2, 3], [4, 7, 6, 5], [0, 4, 5, 1], [1, 5, 6, 2], [2, 6, 7, 3], [3, 7, 4, 0]];
            let tris: Vec<[[f64; 3]; 3]> = faces.iter().flat_map(|q| [[c[q[0]], c[q[1]], c[q[2]]], [c[q[0]], c[q[2]], c[q[3]]]]).collect();
            return view3d::level_slice(&tris, z).into_iter().max_by_key(Vec::len).unwrap_or_default();
        }
        c[..4].iter().map(|q| P2(q[0], q[1])).collect()
    };
    let coarse = d.detail == Detail::Coarse;
    let style = |kind: PartKind| m.object_style(crate::graphics::part_row(kind));
    // A line in the part's row's pen, colour and dash, where the view's row gives them.
    let ink = |d: &mut Drawing, pts: &[P2], kind: PartKind, cut: bool, closed: bool| {
        // A cut part the plane misses, though its box reaches it, has nothing to draw.
        if pts.len() < 2 {
            return;
        }
        let row = look.part(kind);
        let (own, pen) = if cut { (&row.cut, style(kind).cut) } else { (&row.projection, style(kind).projection) };
        let color = own.color.map_or(INK, |[r, g, b]| Rgb(r, g, b));
        d.line(pts, own.weight.unwrap_or(pen), if row.halftone { look.fade().apply(color) } else { color }, closed);
        let paper = d.paper();
        if let (Some(k), Some(Prim::Line { dash, .. })) = (own.dash, d.prims.last_mut()) {
            *dash = k.pattern(paper);
        }
    };
    d.owner = Some(id);
    if seen {
        let mut places = std::collections::HashSet::new();
        d.part(Part::Projection);
        for piece in l.pieces() {
            let Some(p) = l.parts.get(piece.first) else { continue };
            let Some(s) = l.shapes.get(p.shape as usize).filter(|s| look.shows_curtain_part(s.kind)) else { continue };
            let whole_part = curtain::Part { centre: piece.centre, ..*p };
            if span(&whole_part, piece.size).1 <= range.cut {
                // One piece, however many parts: no joint where a mullion runs on.
                let whole = curtain::Part { centre: piece.centre, ..*p };
                let r = if s.plan.is_some() { ring(p, s) } else { ring(&whole, &curtain::Shape { size: piece.size, ..s.clone() }) };
                let key = (s.kind, r.iter().map(|q| ((q.0 * 10.0) as i64, (q.1 * 10.0) as i64)).collect::<Vec<_>>());
                if places.insert(key) {
                    ink(d, &r, s.kind, false, true);
                }
            }
        }
        return;
    }
    d.part(Part::Cut);
    let crossing = |p: &curtain::Part, s: &curtain::Shape| {
        let (lo, hi) = span(p, s.size);
        lo <= range.cut && range.cut < hi
    };
    // The panels first, for the mullions to stand over where they touch.
    for p in &l.parts {
        let Some(s) =
            l.shapes.get(p.shape as usize).filter(|s| s.kind == PartKind::Panel && look.shows_curtain_part(s.kind) && crossing(p, s))
        else {
            continue;
        };
        if coarse && !f.leans() {
            // Its middle line, along it.
            let c = corners(p, [s.size[0], s.size[1], 0.0]);
            ink(d, &[P2(c[0][0], c[0][1]), P2(c[1][0], c[1][1])], PartKind::Panel, true, false);
        } else {
            ink(d, &ring(p, s), PartKind::Panel, true, true);
        }
    }
    for p in &l.parts {
        let Some(s) =
            l.shapes.get(p.shape as usize).filter(|s| s.kind == PartKind::Mullion && look.shows_curtain_part(s.kind) && crossing(p, s))
        else {
            continue;
        };
        // A profiled mullion is its outline where the plan cuts it, holes and all; the rest their box's ring. An upright one on
        // an upright face is cut square, so its cut is its own outline: filled in triangles round its holes (a fill has no
        // holes), and its outline and holes inked, each once. One lying in the plane, or on a leaning face, is sliced.
        let own_rings = s.profile.as_ref().filter(|q| q.upright && !f.leans()).map(|q| {
            let [along, up, across] = p.centre;
            let (ax, o) = (f.axes(along, p.turn), f.at(along, up, across));
            let at = |c: &P2| P2(o[0] + ax[0][0] * c.0 + ax[1][0] * c.1, o[1] + ax[0][1] * c.0 + ax[1][1] * c.1);
            q.rings
                .iter()
                .map(|r| {
                    (
                        r.outer.iter().map(at).collect::<Vec<P2>>(),
                        r.holes.iter().map(|h| h.iter().map(at).collect()).collect::<Vec<Vec<P2>>>(),
                    )
                })
                .collect::<Vec<_>>()
        });
        let (fills, rings): (Vec<Vec<P2>>, Vec<Vec<P2>>) = match &own_rings {
            Some(regions) => (
                regions.iter().flat_map(|(outer, holes)| holed(outer, holes)).collect(),
                regions.iter().flat_map(|(outer, holes)| std::iter::once(outer.clone()).chain(holes.iter().cloned())).collect(),
            ),
            None if s.profile.is_some() => {
                let r: Vec<Vec<P2>> = slices(p, s).into_iter().filter(|r| r.len() >= 3).collect();
                (r.clone(), r)
            }
            None => (vec![ring(p, s)], vec![ring(p, s)]),
        };
        if rings.iter().all(|r| r.len() < 3) {
            continue;
        }
        let own = look.part(PartKind::Mullion);
        if !own.cut.no_fill.unwrap_or_else(|| look.no_fill(id, true)) {
            let filled = own.cut.fill.map_or_else(|| look.cut_fill(id, POCHE), |[r, g, b]| Rgb(r, g, b));
            d.fill(&fills, if own.halftone { look.fade().apply(filled) } else { filled });
        }
        for r in &rings {
            ink(d, r, PartKind::Mullion, true, true);
        }
    }
}

/// Region `outer` less `holes` as rings a fill draws with its holes open, a fill having none: the region itself when it has
/// no holes, else its triangles (constrained to its edges, so each front end fills them as they are). Should it not
/// triangulate, its outline whole.
fn holed(outer: &[P2], holes: &[Vec<P2>]) -> Vec<Vec<P2>> {
    if holes.is_empty() {
        return vec![outer.to_vec()];
    }
    crate::triangulation::constrained(outer, holes, &[], &[]).map_or_else(
        |_| vec![outer.to_vec()],
        |t| t.triangles.iter().map(|k| k.iter().map(|i| t.points.get(*i).copied().unwrap_or_default()).collect()).collect(),
    )
}

/// What an object style is asked by: a primitive's owner and its subcategory.
type StyleKey = (Option<Id>, Option<&'static str>);

/// The object style of `owner`'s category; with no owner, what a project's categories start with.
fn style_of(m: &Model, owner: Option<Id>, sub: Option<&'static str>) -> ObjectStyle {
    if let Some(sub) = sub {
        return m.object_style(sub);
    }
    owner.and_then(|id| m.elements.get(id)).map_or_else(|| m.object_style(""), |e| m.object_style_of(e))
}

/// The pen of an edge of `owner`'s solids seen past a cut or in a 3D view, `sub` its part's row of Visibility/Graphics.
pub(crate) fn projection_pen(m: &Model, owner: Id, sub: Option<&'static str>) -> Pen {
    let styled = sub.filter(|s| crate::styles::model_sub(s).is_some() || crate::graphics::CURTAIN_PARTS.contains(s));
    style_of(m, Some(owner), styled).projection
}

/// Whether what `owner` is draws in the annotation's pens: a dimension, a tag, text, a spot elevation, a grid, a level, a
/// room's tag, the mark of a section or an elevation. The rest is the model's.
fn annotates(m: &Model, owner: Option<Id>) -> bool {
    // An annotation family that doesn't grow with the view is drawn in the model's line weights, as its size is the
    // model's too; on a sheet every symbol is annotation, which the sheet's own draw says.
    if let Some(Element::Annotation(a)) = owner.and_then(|id| m.elements.get(id)) {
        return m.families.get(&a.family).is_none_or(|f| f.paper_scale());
    }
    matches!(
        owner.and_then(|id| m.elements.get(id)),
        Some(
            Element::Dimension(_)
                | Element::Tag(_)
                | Element::Text(_)
                | Element::Table(_)
                | Element::GraphicLegend(_)
                | Element::Spot(_)
                | Element::NorthArrow(_)
                | Element::Grid(_)
                | Element::ScopeBox(_)
                | Element::Level(_)
                | Element::Room(_)
                | Element::Section(_)
                | Element::Elevation(_)
        )
    )
}

/// Boxes `(lo, hi)` by cells of a grid, to find those within `past` of one another without asking each of every other.
pub(crate) struct BoxGrid<'a> {
    boxes: &'a [(P2, P2)],
    past: f64,
    side: f64,
    cells: std::collections::HashMap<(i64, i64), Vec<usize>>,
    /// The boxes too big (or not finite) for cells: near anything.
    big: Vec<usize>,
}

impl<'a> BoxGrid<'a> {
    /// The most cells one box goes in.
    const MAX_CELLS: i64 = 256;

    pub(crate) fn new(boxes: &'a [(P2, P2)], past: f64) -> BoxGrid<'a> {
        // Cells about as big as a box is, by the median of their larger sides.
        let mut sides: Vec<f64> =
            boxes.iter().map(|(lo, hi)| (hi.0 - lo.0).max(hi.1 - lo.1)).filter(|s| s.is_finite() && *s >= 0.0).collect();
        sides.sort_by(f64::total_cmp);
        let side = sides.get(sides.len() / 2).copied().unwrap_or(1.0).max(1.0) + 2.0 * past;
        let mut grid = BoxGrid { boxes, past, side, cells: std::collections::HashMap::new(), big: Vec::new() };
        for (i, b) in boxes.iter().enumerate() {
            match grid.cells_of(b) {
                Some([x0, y0, x1, y1]) => {
                    for x in x0..=x1 {
                        for y in y0..=y1 {
                            grid.cells.entry((x, y)).or_default().push(i);
                        }
                    }
                }
                None => grid.big.push(i),
            }
        }
        grid
    }

    /// The cells box `b`, grown by `past`, reaches; none when it is too big for them.
    fn cells_of(&self, (lo, hi): &(P2, P2)) -> Option<[i64; 4]> {
        let cell = |v: f64| (v / self.side).floor();
        let c = [cell(lo.0 - self.past), cell(lo.1 - self.past), cell(hi.0 + self.past), cell(hi.1 + self.past)];
        if !c.iter().all(|v| v.is_finite() && v.abs() < 1e15) {
            return None;
        }
        let [x0, y0, x1, y1] = c.map(|v| v as i64);
        ((x1 - x0 + 1).saturating_mul(y1 - y0 + 1) <= Self::MAX_CELLS).then_some([x0, y0, x1, y1])
    }

    /// The boxes but `i` within `past` of box `i`, and perhaps others near, in order: those in a cell it reaches, and the
    /// big ones (with box `i` big, every one).
    pub(crate) fn near(&self, i: usize) -> Vec<usize> {
        let Some(b) = self.boxes.get(i) else { return Vec::new() };
        let mut found: Vec<usize> = match self.cells_of(b) {
            Some([x0, y0, x1, y1]) => {
                let mut v: Vec<usize> = self.big.clone();
                for x in x0..=x1 {
                    for y in y0..=y1 {
                        v.extend(self.cells.get(&(x, y)).into_iter().flatten().copied());
                    }
                }
                v
            }
            None => (0..self.boxes.len()).collect(),
        };
        found.sort_unstable();
        found.dedup();
        let ((a, b), past) = (*b, self.past);
        found
            .into_iter()
            .filter(|&j| {
                j != i
                    && self
                        .boxes
                        .get(j)
                        .is_some_and(|(c, d)| a.0 <= d.0 + past && c.0 <= b.0 + past && a.1 <= d.1 + past && c.1 <= b.1 + past)
            })
            .collect()
    }
}

/// What of each cut outline is the edge of what the view cuts, as runs of points: its edges, but for the stretches
/// another outline lies against on their outer side, where two walls meet at a join or one runs into another; where two
/// runs meet, each carried on `reach` mm round the corner ([`turn_corners`]). Of the outlines `of` takes and those next to them:
/// a run carried on round a corner reads the runs of what meets it there, and so what lies next to that.
fn cut_edges(outlines: &[(Id, Vec<P2>)], reach: f64, of: &dyn Fn(Id) -> bool) -> Vec<(Id, Vec<Vec<P2>>)> {
    union_edges(outlines, 1.0, Some(reach), of)
}

/// The exposed edges of a union of planar polygons. Probe `past` millimetres on the outside
/// of each edge. The spatial grid limits each edge to nearby polygons.
fn union_edges(outlines: &[(Id, Vec<P2>)], past: f64, reach: Option<f64>, of: &dyn Fn(Id) -> bool) -> Vec<(Id, Vec<Vec<P2>>)> {
    let boxes: Vec<(P2, P2)> = outlines
        .iter()
        .map(|(_, o)| {
            o.iter().fold((P2(f64::MAX, f64::MAX), P2(f64::MIN, f64::MIN)), |(lo, hi), p| {
                (P2(lo.0.min(p.0), lo.1.min(p.1)), P2(hi.0.max(p.0), hi.1.max(p.1)))
            })
        })
        .collect();
    let near = |i: usize, j: usize| {
        let ((a, b), (c, d)) = (boxes[i], boxes[j]);
        i != j && a.0 <= d.0 + past && c.0 <= b.0 + past && a.1 <= d.1 + past && c.1 <= b.1 + past
    };
    let grid = BoxGrid::new(&boxes, past);
    // Those asked for, those next to them, whose runs are given too, and those next to those, whose runs' ends theirs may carry
    // on along: all, where all are asked for.
    let asked: Vec<bool> = outlines.iter().map(|(id, _)| of(*id)).collect();
    let (given, made) = if asked.iter().all(|a| *a) {
        (asked.clone(), asked)
    } else {
        let grow = |set: &[bool]| {
            let mut out = set.to_vec();
            for (i, _) in set.iter().enumerate().filter(|(_, s)| **s) {
                for j in grid.near(i).into_iter().filter(|&j| near(i, j)) {
                    out[j] = true;
                }
            }
            out
        };
        let given = grow(&asked);
        let made = grow(&given);
        (given, made)
    };
    let mut out = Vec::with_capacity(outlines.len());
    let mut kept = Vec::with_capacity(outlines.len());
    for (i, (id, o)) in outlines.iter().enumerate() {
        if !made[i] {
            continue;
        }
        kept.push(given[i]);
        let found = grid.near(i);
        // Its twin, which tests hold it to: every outline asked.
        #[cfg(test)]
        assert_eq!(found, (0..outlines.len()).filter(|&j| near(i, j)).collect::<Vec<_>>(), "the outlines near outline {i}");
        let others: Vec<&[P2]> = found.into_iter().filter(|&j| near(i, j)).map(|j| outlines[j].1.as_slice()).collect();
        if others.is_empty() {
            let mut ring = o.clone();
            ring.extend(o.first().copied());
            out.push((*id, vec![ring]));
            continue;
        }
        // Outward is to the right of a counter-clockwise ring.
        let ccw = geom::area(o) > 0.0;
        let mut runs: Vec<Vec<P2>> = Vec::new();
        for (a, b) in geom::ring_edges(o) {
            if a.dist(b) <= 0.0 {
                continue;
            }
            let out_of = ((b - a).perp() * if ccw { -1.0 } else { 1.0 }).unit() * past;
            for (p, q, against) in edge_pieces(a, b, &others, out_of) {
                if against.is_some() {
                    continue;
                }
                match runs.last_mut() {
                    Some(run) if run.last().is_some_and(|l| l.dist(p) < 1e-9) => run.push(q),
                    _ => runs.push(vec![p, q]),
                }
            }
        }
        // A run that ends where the first starts goes on round.
        if runs.len() > 1
            && let (Some(first), Some(last)) = (runs.first().and_then(|r| r.first().copied()), runs.last().and_then(|r| r.last().copied()))
            && first.dist(last) < 1e-9
        {
            let mut last = runs.pop().unwrap_or_default();
            last.extend(runs[0].iter().skip(1));
            runs[0] = last;
        }
        out.push((*id, runs));
    }
    if let Some(reach) = reach {
        turn_corners(&mut out, reach);
    }
    out.into_iter().zip(kept).filter_map(|(run, kept)| kept.then_some(run)).collect()
}

/// Edge `a` to `b` of an outline in pieces, cut where an edge of `others` crosses it, or starts or ends on it: each piece's
/// ends, and which of `others` (by place) holds the point `out_of` past its middle, the piece lying against that one.
pub(crate) fn edge_pieces(a: P2, b: P2, others: &[&[P2]], out_of: P2) -> Vec<(P2, P2, Option<usize>)> {
    let len = a.dist(b);
    let mut ts = vec![0.0, 1.0];
    for (c, e) in others.iter().flat_map(|r| geom::ring_edges(r)) {
        ts.extend(geom::crossing(a, b, c, e));
        for p in [c, e] {
            if geom::dist_to_segment(p, a, b) < 1e-6 * len.max(1.0) {
                ts.push(geom::param_on_segment(p, a, b));
            }
        }
    }
    ts.sort_by(f64::total_cmp);
    ts.dedup_by(|x, y| (*x - *y) * len < 1e-6);
    ts.windows(2)
        .map(|w| {
            let (p, q) = (a + (b - a) * w[0], a + (b - a) * w[1]);
            let probe = (p + q) * 0.5 + out_of;
            (p, q, others.iter().position(|r| geom::contains(r, probe)))
        })
        .collect()
}

/// A run of [`cut_edges`] in its category's pen: one that comes back to where it starts (an outline nothing lies against)
/// closed, so none of its corners is a line's round end.
fn ink_cut(d: &mut Drawing, run: &[P2]) {
    match run.split_last() {
        Some((last, ring)) if ring.len() > 2 && ring[0].dist(*last) < 1e-9 => d.line(ring, BY_CATEGORY, INK, true),
        _ => d.line(run, BY_CATEGORY, INK, false),
    }
}

/// Each run that ends where another ends (two walls' outlines meeting at a corner) carried on `reach` mm (or the other's
/// first edge, if shorter) along the other: so the corner is a join inside a line, mitred square, not two ends meeting with
/// a notch between them. What's carried on draws over the other's line, in its place.
fn turn_corners(runs: &mut [(Id, Vec<Vec<P2>>)], reach: f64) {
    // Every end: its point, and the way its run goes from it.
    let ends: Vec<(P2, P2)> = runs
        .iter()
        .flat_map(|(_, rs)| rs)
        .filter(|r| r.len() >= 2 && r.first().zip(r.last()).is_some_and(|(a, b)| a.dist(*b) > 1e-9))
        .flat_map(|r| {
            let n = r.len();
            [(r[0], r[1]), (r[n - 1], r[n - 2])]
        })
        .collect();
    // The ends by cell of a micron (a match is within a millionth of a millimetre, in its cell or the next); the ends
    // that aren't finite numbers are asked every time.
    const CELL: f64 = 1e-3;
    let key = |p: P2| ((p.0 / CELL).floor(), (p.1 / CELL).floor());
    let fits = |(x, y): (f64, f64)| x.is_finite() && y.is_finite() && x.abs() < 1e15 && y.abs() < 1e15;
    let mut cells: std::collections::HashMap<(i64, i64), Vec<usize>> = std::collections::HashMap::new();
    let mut loose = Vec::new();
    for (i, (p, _)) in ends.iter().enumerate() {
        match key(*p) {
            k if fits(k) => cells.entry((k.0 as i64, k.1 as i64)).or_default().push(i),
            _ => loose.push(i),
        }
    }
    let on = |at: P2, from: P2| {
        let matches = |i: &usize| ends.get(*i).is_some_and(|(p, q)| p.dist(at) < 1e-6 && q.dist(from) > 1e-9);
        // The first that matches, as a search of every end in order would find.
        let first = match key(at) {
            k if fits(k) => {
                let (x, y) = (k.0 as i64, k.1 as i64);
                let near = (x - 1..=x + 1).flat_map(|x| (y - 1..=y + 1).map(move |y| (x, y)));
                near.filter_map(|c| cells.get(&c)).flatten().chain(&loose).copied().filter(matches).min()
            }
            _ => (0..ends.len()).find(matches),
        };
        #[cfg(test)]
        assert_eq!(first, (0..ends.len()).find(|i| matches(i)), "the end a run carries on along");
        first.and_then(|i| ends.get(i)).map(|(p, q)| {
            let len = p.dist(*q);
            *p + (*q - *p) * (reach.min(len) / len)
        })
    };
    for r in runs.iter_mut().flat_map(|(_, rs)| rs.iter_mut()) {
        let n = r.len();
        if n < 2 || r[0].dist(r[n - 1]) <= 1e-9 {
            continue;
        }
        let (head, tail) = (on(r[0], r[1]), on(r[n - 1], r[n - 2]));
        if let Some(q) = tail {
            r.push(q);
        }
        if let Some(q) = head {
            r.insert(0, q);
        }
    }
}

/// How far plan `key` is turned on screen, degrees counter-clockwise: oriented to true north, the active site's rotation (the
/// angle to true north, clockwise from project north), so true north is up; else 0.
/// A plan on a turned scope box turns by the box's turn the other way, so the box stands upright ([`Crop`]).
pub fn view_angle(m: &Model, key: impl Key) -> f64 {
    let key = m.guid(key);
    if let Some(a) = crate::scope_box::crop_turn(m, key) {
        return a;
    }
    match crate::graphics::graphics_of(m, key) {
        Some(g) if g.orientation == crate::graphics::Orientation::TrueNorth => {
            let a = m.site().rotation;
            if a.is_finite() { a } else { 0.0 }
        }
        _ => 0.0,
    }
}

/// A plan's crop region as it shows: the box from `lo` to `hi` in the plan's own terms, which are the model's turned `turn`
/// degrees counter-clockwise about the origin. Only a plan on a turned scope box is turned so ([`crate::scope_box::crop_turn`]),
/// and it is turned on screen by as much ([`view_angle`]), so its crop stands upright on screen as the box does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crop {
    pub lo: P2,
    pub hi: P2,
    pub turn: f64,
}

impl Crop {
    /// Plan `key`'s crop region as it shows; none for a plan not cropped.
    pub fn of(m: &Model, key: impl Key) -> Option<Crop> {
        let key = m.guid(key);
        let turn = crate::scope_box::crop_turn(m, key).unwrap_or(0.0);
        m.shown_crop(key).map(|[lo, hi]| Crop { lo, hi, turn })
    }

    pub(crate) fn framed(&self, p: P2) -> P2 {
        if self.turn == 0.0 { p } else { turn(p, self.turn) }
    }

    pub(crate) fn out_of_frame(&self, p: P2) -> P2 {
        if self.turn == 0.0 { p } else { turn(p, -self.turn) }
    }

    /// Whether model point `p` is inside it.
    pub fn inside(&self, p: P2) -> bool {
        let q = self.framed(p);
        (self.lo.0..=self.hi.0).contains(&q.0) && (self.lo.1..=self.hi.1).contains(&q.1)
    }

    /// Whether box `[x0, y0, x1, y1]` of the model may reach into it.
    pub(crate) fn meets(&self, [x0, y0, x1, y1]: [f64; 4]) -> bool {
        let at = [P2(x0, y0), P2(x1, y0), P2(x1, y1), P2(x0, y1)].map(|p| self.framed(p));
        let span = |xs: [f64; 4]| xs.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| (lo.min(*x), hi.max(*x)));
        let ((l, r), (b, t)) = (span(at.map(|p| p.0)), span(at.map(|p| p.1)));
        l <= self.hi.0 && r >= self.lo.0 && b <= self.hi.1 && t >= self.lo.1
    }

    /// As much of the line from `a` to `b` as lies inside it, in the model's terms.
    pub fn clip(&self, a: P2, b: P2) -> Option<(P2, P2)> {
        let (x, y) = clip(self.framed(a), self.framed(b), self.lo, self.hi)?;
        Some((self.out_of_frame(x), self.out_of_frame(y)))
    }

    /// Its four corners, in the model's terms.
    pub fn corners(&self) -> [P2; 4] {
        let (lo, hi) = (self.lo, self.hi);
        [lo, P2(hi.0, lo.1), hi, P2(lo.0, hi.1)].map(|p| self.out_of_frame(p))
    }
}

/// `p` turned `angle` degrees counter-clockwise about the origin.
fn turn(p: P2, angle: f64) -> P2 {
    let (sin, cos) = angle.to_radians().sin_cos();
    P2(p.0 * cos - p.1 * sin, p.0 * sin + p.1 * cos)
}

/// `degrees`' sine and cosine, exact at the quarter turns: a 90° turn leaves no 6.1e-17 in a coordinate.
pub(crate) fn sin_cos_degrees(degrees: f64) -> (f32, f32) {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let snap = |v: f64| {
        if v.abs() < 1e-12 {
            0.0
        } else if (v.abs() - 1.0).abs() < 1e-12 {
            v.signum()
        } else {
            v
        }
    };
    (snap(sin) as f32, snap(cos) as f32)
}

/// A sine/cosine pair with values within `1e-6` of `0`, `1` or `-1` snapped exactly: a quarter turn
/// must not leave `6e-8` in a coordinate.
fn snap_sin_cos((sin, cos): (f32, f32)) -> (f32, f32) {
    let snap = |v: f32| {
        if v.abs() < 1e-6 {
            0.0
        } else if (v.abs() - 1.0).abs() < 1e-6 {
            v.signum()
        } else {
            v
        }
    };
    (snap(sin), snap(cos))
}

/// [`fit`] for a view turned `angle`: the points fitted as they lie on screen, the middle taken back to the model's.
pub(crate) fn fit_turned(pts: &[P2], width: u32, height: u32, n: f64, angle: f64) -> View {
    if angle == 0.0 {
        return fit(pts, width, height, n);
    }
    let on_screen: Vec<P2> = pts.iter().map(|p| turn(*p, angle)).collect();
    let v = fit(&on_screen, width, height, n);
    let c = turn(P2(v.cx, v.cy), -angle);
    View { cx: c.0, cy: c.1, angle, ..v }
}

/// Where [`plan`] and [`ceiling_plan`] stand the view of `level` to fit it into `width` x `height` px, without drawing it: what
/// a window asks of a plan it fits, a tower's storey being a drawing of a hundred thousand primitives.
pub fn plan_fit(m: &Model, level: impl Key, width: u32, height: u32, ceiling: bool) -> View {
    let level = m.guid(level);
    let mut shows = if ceiling { plan_shows(m, level) } else { plan_noted_extent(m, level) };
    shows.extend(revision_clouds::fit_points(m, level, ceiling));
    fit_turned(&shows, width, height, scale_of(m, level), view_angle(m, level))
}

/// The plan of `level` fitted into `width` x `height` px, as an image of it is made: with its name lettered at its bottom left.
pub fn plan(m: &Model, level: impl Key, width: u32, height: u32) -> Drawing {
    let level = m.guid(level);
    let view = plan_fit(m, level, width, height, false);
    draw_plan(m, level, view, false, annotation(m, level, view), scale_of(m, level), true)
}

/// The plan of `level` and nothing of the view's own, no name lettered, filling a picture of `width` by `height` px: a
/// family's preview.
pub(crate) fn bare_plan(m: &Model, level: impl Key, width: u32, height: u32) -> Drawing {
    let level = m.guid(level);
    let shows = plan_shows(m, level);
    let lo = shows.iter().fold(P2(f64::MAX, f64::MAX), |a, p| P2(a.0.min(p.0), a.1.min(p.1)));
    let hi = shows.iter().fold(P2(f64::MIN, f64::MIN), |a, p| P2(a.0.max(p.0), a.1.max(p.1)));
    let (lo, hi) = if shows.is_empty() { (P2(-500.0, -500.0), P2(500.0, 500.0)) } else { (lo, hi) };
    let room = |px: u32, long: f64| f64::from(px) * 0.9 / long.max(50.0);
    let scale = room(width, hi.0 - lo.0).min(room(height, hi.1 - lo.1));
    let view = View { angle: 0.0, scale, cx: (lo.0 + hi.0) / 2.0, cy: (lo.1 + hi.1) / 2.0, width, height };
    // Symbols reach past what a plan is fitted to (a leaf's swing): drawn small first, to see how far.
    let small = View { scale: scale / 4.0, ..view };
    // Its pens as wide as a sheet's on the screen, however near the family is seen.
    let draw = |view: View| draw_plan(m, level, view, false, annotation(m, level, view), sheet::DENSITY * 1.2 / view.scale, false);
    let (mut lo, mut hi) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
    for prim in &draw(small).prims {
        let points = match prim {
            Prim::Line { pts, .. } => std::slice::from_ref(pts),
            Prim::Fill { rings, .. } => rings.as_slice(),
            _ => &[],
        };
        for p in points.iter().flatten().filter(|p| p.0.is_finite() && p.1.is_finite()) {
            lo = (lo.0.min(p.0), lo.1.min(p.1));
            hi = (hi.0.max(p.0), hi.1.max(p.1));
        }
    }
    if lo.0 > hi.0 || lo.1 > hi.1 {
        return draw(view);
    }
    let across = |a: f32, b: f32| f64::from(b - a) / small.scale;
    let scale = room(width, across(lo.0, hi.0)).min(room(height, across(lo.1, hi.1)));
    let middle = |a: f32, b: f32, px: u32| (f64::from(a + b) - f64::from(px)) / 2.0 / small.scale;
    let view = View { scale, cx: view.cx + middle(lo.0, hi.0, width), cy: view.cy - middle(lo.1, hi.1, height), ..view };
    draw(view)
}

/// What a plan of `level` takes on paper: all it shows, or cropped, its crop region and the grids'
/// ends at its edges.
pub(crate) fn plan_extent(m: &Model, level: impl Key) -> Vec<P2> {
    match Crop::of(m, level) {
        None => plan_shows(m, level),
        Some(c) => {
            let lookup = m.lookup();
            let grids = lookup.grids().filter_map(|id| match m.elements.get(id) {
                Some(Element::Grid(g)) => c.clip(g.start, g.end),
                _ => None,
            });
            c.corners().into_iter().chain(grids.flat_map(|(a, b)| [a, b])).collect()
        }
    }
}

/// [`plan_extent`], with the margins of its annotation crop where that is on: what an image or a window shows of it. A sheet
/// frames it by its crop region alone, so its place on the paper stays as its annotation crop changes.
fn plan_noted_extent(m: &Model, level: impl Key) -> Vec<P2> {
    let level = m.guid(level);
    let mut pts = plan_extent(m, level);
    if let Some(c) = annotation_area(m, level) {
        pts.extend(c.corners());
    }
    pts
}

/// The box view `key`'s annotation crop keeps, when it is on and the view is cropped.
fn annotation_area(m: &Model, key: impl Key) -> Option<Crop> {
    let key = m.guid(key);
    crate::annotation_crop::of(m, key).filter(|a| a.on)?;
    crate::annotation_crop::region(m, key)
}

/// Whether a section's or elevation's marker shows in a plan looking through `look`: a member
/// naming no phase shows on every plan, as it always has; one set to a phase shows only in plans
/// of that phase — the phase the plan shows, declared or its last.
fn marker_in_phase(m: &Model, v: &crate::model::Section, look: &Look) -> bool {
    v.graphics.resolved(m).phase.as_deref().is_none_or(|p| Some(p) == look.phase())
}

/// Everything a plan of `level` shows, uncropped: its walls, floors, rooms, dimensions, tags,
/// notes and spot elevations, the grids, the marks of the sections and elevations, its CAD imports and its pictures.
pub(crate) fn plan_shows(m: &Model, plan: impl Key) -> Vec<P2> {
    let key = m.guid(plan);
    let shows = plan_shows_among(m, key, true);
    // Its twin, which tests hold it to, as [`draw_plan`]'s.
    #[cfg(test)]
    assert!(
        shows == regions::uncounted(|| plan_shows_among(m, key, false)),
        "a plan shows other things among the elements that may show in it"
    );
    shows
}

/// `sheet::kept`'s `reach` takes of each element what this does: a kind that shows something more here shows it there too.
fn plan_shows_among(m: &Model, key: Guid, among: bool) -> Vec<P2> {
    // The plan's own guid says what it is: its graphics, range and annotation; its level is what it shows of the model.
    let level = m.plan_level(key).map_or(key, |l| m.guid(l));
    let r = m.shown_range(key);
    let look = Look::of(m, key);
    let index = match m.derived.made(&m.elements) {
        Some(_) if among => None,
        _ => Some(walls::Index::new(m)),
    };
    let index = index.as_ref();
    let mut components = crate::component_geometry::Components::new(m);
    let elements: Vec<(Id, &Element)> = if among {
        // The fit asks for model lines across storeys and for component outlines on this level.
        let components = plan_components(m, level, &r, false, None, true);
        plan_elements(m, key, level, &r, false, &components, None)
    } else {
        m.elements.iter().map(|(id, e)| (*id, e)).collect()
    };
    let mut extent: Vec<P2> = cut_outlines(m, &elements, r.cut, &look, index, None).into_iter().flat_map(|(_, o)| o).collect();
    extent.extend(seen_below(m, &elements, level, &r, &look, index, None).into_iter().flat_map(|(_, o, _)| o));
    // What of a leaning or stacked column the plan shows past its cut.
    for (_, e) in elements.iter().filter(|(id, e)| look.shows(*id) && e.column().is_some() && m.reaches_past_its_cut(e)) {
        if m.member_heights(e).is_some_and(|(lo, hi)| lo <= r.cut && r.cut < hi) {
            extent.extend(m.member_between(e, |_| 0.0, r.depth, r.top).into_iter().flatten());
        }
    }
    // Industrial doors include equipment above and off the opening: Zoom to Fit must retain those dashed outlines too.
    for (_, e) in elements.iter().filter(|(id, _)| look.shows(*id)) {
        if let Element::Door(o) = e
            && let (Some(t), Some(w)) = (m.opening_type(e), m.wall(o.host))
            && t.operation.is_some_and(crate::model::Operation::industrial)
            && o.family.is_none()
            && m.spans(w, r.cut)
            && m.own_base(w) + o.sill <= r.cut
            && r.cut < m.own_base(w) + o.sill + t.height
        {
            extent.extend(m.opening_pieces(e).into_iter().flat_map(|p| p.outline));
        }
    }
    let detail = detail_of(m, key);
    for (id, e) in elements.iter().filter(|(id, _)| look.shows(*id)) {
        if let Element::Component(c) = e {
            for (ends, sub) in m.component_model_lines(c, Some(detail), true) {
                if model_line_in_plan(ends, &r) && look.line_edge(*id, sub, INK).is_some() {
                    extent.extend(ends.map(|p| P2(p[0], p[1])));
                }
            }
        }
    }
    // A curtain wall is drawn part by part, so neither pass above has it.
    for &(id, e) in elements.iter().filter(|(id, _)| look.shows(*id)) {
        if let Element::Wall(w) = e
            && crate::curtain::pattern(m, w).is_some()
            && r.depth < m.top_z(w)
            && m.base_z(w) <= r.cut
        {
            extent.extend(walls::outline_in(m, id, index));
        }
    }
    // What it shows besides what is cut and seen: of its level, in it, or of the kinds a plan looks for among all.
    let rest: Vec<(Id, &Element)> = if among {
        let lookup = m.lookup();
        let mut ids: std::collections::BTreeSet<Id> = lookup.other().collect();
        ids.extend(lookup.referrers(&level));
        ids.extend(tags_of_level(m, &lookup, level));
        ids.extend(lookup.referrers(&key));
        if let Some(Element::PlanView(crate::model::PlanView { parent: Some(p), .. })) = m.elements.get(key) {
            ids.extend(lookup.referrers(p));
        }
        ids.into_iter().filter_map(|id| Some((id, m.elements.get(id)?))).collect()
    } else {
        m.elements.iter().map(|(id, e)| (*id, e)).collect()
    };
    for (id, e) in rest.iter().filter(|(id, _)| look.shows(*id)) {
        match e {
            Element::CadImport(ci) if ci.level == level && ci.view.is_none_or(|v| v == key) => {
                extent.extend(m.cad_box(*id).into_iter().flatten())
            }
            Element::Image(im) if im.level == Some(level) && im.view.is_none_or(|v| v == key) => {
                extent.extend(im.bounds(m).into_iter().flatten())
            }
            Element::Floor(Floor { level: l, boundary, .. })
            | Element::Ceiling(Ceiling { level: l, boundary, .. })
            | Element::Shaft(Shaft { level: l, boundary, .. })
            | Element::Toposolid(crate::model::Toposolid { level: l, boundary, .. })
                if *l == level =>
            {
                extent.extend(boundary)
            }
            Element::Toposurface(t) if r.zone(t.range().0, t.range().1).is_some_and(|z| z != Zone::Above) => extent.extend(t.extent()),
            Element::Room(r) if r.level == level => extent.push(r.point),
            Element::Mass(ms) if m.mass_cut_by(ms, r.cut) => extent.extend(m.mass_outline(ms, r.cut)),
            Element::Component(c) if c.level == level => {
                extent.extend(components.outlines(c));
                for (mark, ..) in m.component_marks(c) {
                    extent.extend(mark.points());
                }
            }
            Element::Grid(g) => extent.extend([g.start, g.end]),
            Element::ScopeBox(b) if b.drawn_in(Some(key), b.crossed_at(r.cut)) => extent.extend(&b.outline),
            Element::RoomSeparator(rs) if rs.level == level => extent.extend([rs.start, rs.end]),
            Element::AreaLine(l) if l.level == level && crate::areas::set_shown(m, key) == Some(l.set.as_str()) => {
                extent.extend(l.curve.points())
            }
            Element::PropertyLine(pl) if pl.level == level => extent.extend(&pl.points),
            Element::PlantingArea(a) if a.level == level => extent.extend(&a.boundary),
            Element::Creeper(x) if x.level == level => extent.extend(x.plan(m).into_iter().flatten()),
            Element::Hedge(h) if h.level == level => {
                extent.extend(crate::site::hedge::bed(h).places.iter().map(|p| p.at).chain(h.line.iter().copied()))
            }
            Element::Dimension(dm) if m.annotation_in(e, key, false) => extent.push(dm.at),
            Element::Section(v) | Element::Elevation(v) if marker_in_phase(m, v, &look) => {
                let shift = plan_label_shift(m, key, v.label_offset);
                extent.extend([v.start, v.end].into_iter().chain(v.mark));
                extent.extend([v.start + shift, v.end + shift].into_iter().chain(v.mark.map(|q| q + shift)));
            }
            Element::DetailView(v) if m.same(v.parent, key) => extent.extend(callout_extent(m, *id, v)),
            Element::Tag(t) if m.annotation_in(e, key, false) => extent.extend(m.tag_points(t).into_iter().skip(1)),
            // A multistorey stair is on the plan of every level it passes.
            Element::Stair(st) if st.multistorey && m.storeys(st).iter().any(|s| s.0 == level) => {
                if let Some(l) = stairs::layout(m, e) {
                    extent.extend(l.runs.iter().flat_map(|r| r.ring()).chain(l.pads.into_iter().flat_map(|p| p.ring)));
                }
            }
            Element::Stair(Stair { level: l, top_level: t, .. }) | Element::Ramp(Ramp { level: l, top_level: t, .. })
                if *l == level || *t == Some(level) =>
            {
                if let Some(l) = stairs::layout(m, e) {
                    extent.extend(l.runs.iter().flat_map(|r| r.ring()).chain(l.pads.into_iter().flat_map(|p| p.ring)));
                }
            }
            Element::Railing(rl) if rl.storey.is_none() && m.level_of(e) == Some(level) => {
                extent.extend(stairs::railing(m, rl).into_iter().map(|(p, _)| p))
            }
            crate::model::run_arm!(_) if m.level_of(e) == Some(level) => match crate::site::curb::Swept::of(m, e) {
                Some(b) => extent.extend(b.rings().into_iter().flatten()),
                None => extent.extend(crate::runs::outline_in(m, *id, index)),
            },
            Element::Roof(r) if r.level == level || m.level_above(level) == Some(r.level) => extent.extend(m.roof_outline(r)),
            Element::Text(n) if m.annotation_in(e, key, false) => extent.extend(std::iter::once(n.at).chain(n.leader_points())),
            Element::Annotation(a) if m.annotation_in(e, key, false) => {
                extent.push(a.at);
                extent.extend(annotation_corners(m, a));
            }
            Element::Table(t) if m.annotation_in(e, key, false) => extent.push(t.at),
            Element::GraphicLegend(g) if m.annotation_in(e, key, false) => extent.push(g.at),
            Element::DetailLine(l) if m.annotation_in(e, key, false) => extent.extend(l.curve.points()),
            Element::FilledRegion(r) if m.annotation_in(e, key, false) => extent.extend(r.sketch.iter().flat_map(|l| l.points())),
            Element::DetailGroup(g) if m.annotation_in(e, key, false) => extent.push(g.at),
            Element::RepeatingDetail(r) if m.annotation_in(e, key, false) => extent.extend(repeat_reach(m, r)),
            Element::Spot(sp) if m.annotation_in(e, key, false) => extent.push(sp.at),
            Element::NorthArrow(n) if m.annotation_in(e, key, false) => extent.push(n.at),
            _ => {}
        }
    }
    extent
}

/// An element that isn't in the model yet, drawn as a plan would draw it, its primitives owned
/// by `id`: what a tool previews. Annotation, doors, windows, columns, components, stairs, ramps, railings, roofs, masses and trusses only.
pub fn sketch(m: &Model, view: View, id: Id, e: &Element) -> Drawing {
    let mut d = Drawing::new(view);
    d.owner = Some(id);
    // Annotation as big as the view it will be in draws it.
    let on = m.annotation_plan(e);
    // A sheet is paper: what is on it is drawn at its own size, whatever scale the project's views are at.
    let paper = on.is_some_and(|v| m.sheet(v).is_some());
    d.k = on.filter(|_| !paper).map_or(1.0, |v| annotation(m, v, view));
    // Its pens as the view it will be in draws them: annotation's, or the plan of its level's.
    let n = on.or_else(|| m.level_of(e)).map_or_else(|| m.units.default_scale(), |v| scale_of(m, v));
    (d.weights, d.paper) = (m.line_weights().at(n), if paper { 1.0 } else { paper_of(n, view.scale) });
    match e {
        Element::Dimension(dm) => dimension(&mut d, m, dm),
        Element::Tag(t) => tag(&mut d, m, t, &crate::rooms::Rooms::new(m), true),
        Element::Text(n) => note(&mut d, m, n),
        Element::Annotation(a) => annotation_symbol(&mut d, m, a, false),
        Element::Table(t) => table::draw(&mut d, m, t),
        Element::GraphicLegend(g) => table::draw_graphic_legend(&mut d, m, g),
        Element::DetailLine(l) => detail_line(&mut d, m, l),
        Element::Image(im) => image(&mut d, m, im),
        Element::FilledRegion(r) => filled_region(&mut d, m, r),
        Element::RepeatingDetail(r) => detail_members(&mut d, m, &r.members(m), paper),
        Element::Spot(sp) if sp.slope => slope_mark(&mut d, sp.at, m.spot_slope(sp)),
        Element::Spot(sp) if sp.coordinate => spots::spot_coordinate(&mut d, m, sp),
        Element::Spot(sp) => spot_mark(&mut d, m, sp, view.px(sp.at), sp.at),
        Element::NorthArrow(n) => north_arrow(&mut d, m, n.at),
        Element::Section(v) => section_mark(&mut d, m, id, v, on),
        Element::Elevation(v) => elevation_mark(&mut d, m, v, on),
        Element::Column(_) | Element::StructuralColumn(_) | Element::Footing(_) => {
            let shaped = m.is_shaped(e);
            let outline = if shaped { m.member_footprint(e, 0.0) } else { m.column_outline(e) };
            for ring in std::iter::once(outline).chain(if shaped { Vec::new() } else { m.column_holes(e) }) {
                d.line(&ring, Pen::HEAVY, INK, true);
            }
        }
        crate::model::run_arm!(_) => {
            for ring in crate::site::curb::Swept::of(m, e).map(|b| b.rings()).unwrap_or_default() {
                d.line(&ring, Pen::HEAVY, INK, true);
            }
            if m.run_geom(e).is_some() {
                // What is already in the model joins as the plan draws it; an element a tool previews before
                // creating it has no neighbours yet and takes its plain outline.
                let ring = if m.elements.get(id) == Some(e) { crate::runs::outline(m, id) } else { m.run_footprint(e) };
                d.line(&ring, Pen::HEAVY, INK, true)
            }
        }
        Element::Component(c) => {
            let mut components = crate::component_geometry::Components::for_view(m, &view);
            component(&mut d, m, &components.pieces(c), false, |_, _, _| {});
            for ([a, b], sub) in m.component_model_lines(c, Some(d.detail), true) {
                d.sub(sub);
                d.line(&[P2(a[0], a[1]), P2(b[0], b[1])], BY_CATEGORY, INK, false);
            }
            d.sub(None);
            if d.detail != Detail::Coarse {
                tagged_marks(&mut d, m, m.component_marks(c), &|_| false);
            }
        }
        // Drawn at its sill, where the cut plane would pass through it whatever the plan's cut is.
        Element::Door(o) | Element::Window(o) => {
            if let Some(w) = m.wall(o.host) {
                // A selected one's model lines, all of them, as a component's are.
                let all = (f64::NEG_INFINITY, f64::INFINITY);
                opening(&mut d, m, e, o, w, m.own_base(w) + o.sill, all, true, &|_| false, true, None, None);
            }
        }
        Element::Stair(st) => stair(&mut d, m, st, st.level, &StairSubs::default(), false),
        Element::Ramp(r) => {
            ramp(&mut d, m, r, r.level, false);
        }
        Element::Railing(rl) => d.line(&stairs::railing(m, rl).into_iter().map(|(p, _)| p).collect::<Vec<_>>(), Pen::MEDIUM, INK, false),
        Element::RoomSeparator(rs) => d.line(&[rs.start, rs.end], Pen::PROJECTION, INK, false),
        Element::AreaLine(l) => d.line(&l.curve.points(), Pen::HEAVY, INK, false),
        Element::PropertyLine(pl) => {
            property_outline(&mut d, pl);
            property_label(&mut d, m, pl, &[]);
        }
        Element::ScopeBox(b) => scope_box(&mut d, b, None),
        Element::Roof(r) => roof(&mut d, m, id, r, false, (None, None), &[]),
        Element::Mass(ms) => d.dashed(&ms.boundary, Pen::MEDIUM, MASS, true),
        // As wide as it is, with a tick where it bears: what it will be is overhead, and is shown for where it goes.
        Element::Truss(t) => {
            if let (Some(ty), Ok(laid)) = (m.types.truss.get(&t.type_name), crate::truss::lay_out(m, t)) {
                for p in &laid.places {
                    for ring in crate::truss::plan(ty, &p.truss, &p.shape) {
                        d.line(&ring, Pen::MEDIUM, INK, true);
                    }
                    truss_ticks(&mut d, &p.truss, Pen::HEAVY);
                }
            } else {
                d.dashed(&[t.start, t.end], Pen::MEDIUM, INK, false);
                truss_ticks(&mut d, t, Pen::HEAVY);
            }
        }
        _ => {}
    }
    let annotation = on.is_some() || matches!(e, Element::Section(_) | Element::Elevation(_));
    let style = m.object_style_of(e);
    d.by_category(&m.line_patterns, |_, _| style.clone());
    d.weigh(|_| annotation);
    d
}

/// A bounded dash-dot outline.
/// A scope box in a plan: its outline dash-dot, each edge as far as the crop lets it (as a grid stops at it), and its name
/// over its northernmost corner.
fn scope_box(d: &mut Drawing, b: &crate::scope_box::ScopeBox, crop: Option<Crop>) {
    let dash = d.note_dash(&SCOPE_BOX_DASH);
    for (a, q) in geom::ring_edges(&b.outline) {
        if let Some((a, q)) = crop.map_or(Some((a, q)), |c| c.clip(a, q)) {
            d.stroke(vec![d.view.px(a), d.view.px(q)], Pen::FINE, SCOPE_BOX, dash.clone(), false);
        }
    }
    // Its name over its corner highest on screen (a turned plan's top isn't the north), the left one of two as high.
    let top = b.outline.iter().map(|p| (*p, d.view.px(*p))).fold(None::<(P2, (f32, f32))>, |best, (p, at)| match best {
        Some((q, was)) if was.1 < at.1 - 0.5 || ((was.1 - at.1).abs() <= 0.5 && was.0 <= at.0) => Some((q, was)),
        _ => Some((p, at)),
    });
    if let Some((_, (x, y))) = top.filter(|(p, _)| crop.is_none_or(|c| c.inside(*p))) {
        let (h, gap) = (d.px(10.0), d.px(6.0));
        d.text(&b.name, (x, y - gap - h / 2.0), h, SCOPE_BOX);
    }
}

fn property_outline(d: &mut Drawing, pl: &crate::model::PropertyLine) {
    let px: Vec<(f32, f32)> = pl.points.iter().chain(pl.points.first()).map(|p| d.view.px(*p)).collect();
    let length: f32 = px.windows(2).map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1)).sum();
    let pattern = [(24.0_f32, true), (5.0, false), (2.0, true), (5.0, false)];
    if !length.is_finite() || length > 360_000.0 {
        d.line(&pl.points, BY_CATEGORY, INK, true);
    } else {
        let (mut part, mut left) = (0, pattern[0].0);
        for w in px.windows(2) {
            let (a, b) = (w[0], w[1]);
            let len = (b.0 - a.0).hypot(b.1 - a.1);
            if len <= 0.0 {
                continue;
            }
            let mut at = 0.0;
            while at < len {
                let next = (at + left).min(len);
                if pattern[part].1 {
                    let p = |t: f32| (a.0 + (b.0 - a.0) * t / len, a.1 + (b.1 - a.1) * t / len);
                    d.stroke(vec![p(at), p(next)], BY_CATEGORY, INK, None, false);
                }
                left -= next - at;
                at = next;
                if left <= 0.05 {
                    part = (part + 1) % pattern.len();
                    left = pattern[part].0;
                }
            }
        }
    }
}

/// Actual lettering bounds, including round stroke caps and accents.
fn text_bounds(prims: &[Prim]) -> Option<[f32; 4]> {
    let mut bounds: Option<[f32; 4]> = None;
    for p in prims {
        if let Prim::Line { pts, width, .. } = p {
            for &(x, y) in pts {
                let r = width / 2.0;
                bounds = Some(match bounds {
                    None => [x - r, y - r, x + r, y + r],
                    Some(b) => [b[0].min(x - r), b[1].min(y - r), b[2].max(x + r), b[3].max(y + r)],
                });
            }
        }
    }
    bounds
}

/// Keep the centroid label unless it conflicts with a visible room tag. Move only the property
/// lettering above conflicting tags, with a paper-sized gap; no model or room anchor is edited.
/// Room bounds run from bottom to top, so one pass also clears rooms met on the way up.
fn property_label(d: &mut Drawing, m: &Model, pl: &crate::model::PropertyLine, rooms: &[[f32; 4]]) {
    let from = d.prims.len();
    let (x, y) = d.view.px(geom::centroid(&pl.points));
    let height = d.px(10.0);
    d.text(&pl.name, (x, y - height), height, INK);
    let (area, unit) = m.area(geom::area(&pl.points).abs());
    d.text(&format!("{area:.2} {unit}"), (x, y + height), height, INK);
    let Some(mut b) = text_bounds(&d.prims[from..]) else { return };
    let gap = d.px(4.0).max(2.0);
    let mut dy = 0.0;
    for r in rooms {
        if b[0] < r[2] + gap && r[0] < b[2] + gap && b[1] < r[3] + gap && r[1] < b[3] + gap {
            let shift = r[1] - gap - b[3];
            b[1] += shift;
            b[3] += shift;
            dy += shift;
        }
    }
    if dy != 0.0 {
        for p in &mut d.prims[from..] {
            *p = p.clone().moved(0.0, dy);
        }
    }
}

/// A reinforcing bar seen from above: its line, with each point once after another, thin; a bar that stands, a dot as thick as it
/// is. `seen` keeps what was drawn, so what lies on it is not drawn again.
fn bar_in_plan(d: &mut Drawing, rb: &crate::model::Rebar, dashed: bool, seen: &mut std::collections::HashSet<Vec<(i64, i64)>>) {
    let mut pts: Vec<P2> = Vec::new();
    for p in &rb.path {
        let q = P2(p[0], p[1]);
        if pts.last().is_none_or(|last| last.dist(q) > TOL) {
            pts.push(q);
        }
    }
    let px: Vec<(f32, f32)> = pts.iter().map(|p| d.view.px(*p)).collect();
    if !seen.insert(px.iter().map(|(x, y)| ((x * 10.0).round() as i64, (y * 10.0).round() as i64)).collect()) {
        return;
    }
    match pts.as_slice() {
        [] => {}
        [at] => {
            // At least a pixel across, so a thin bar seen end on is there.
            let r = (rb.diameter / 2.0).max(1.0 / d.view.scale);
            let ring: Vec<P2> = (0..12).map(|i| *at + crate::model::heading(f64::from(i) * 30.0) * r).collect();
            d.fill(&[ring], INK);
        }
        _ => {
            let dash = if dashed { d.dash(&DASHED) } else { None };
            d.stroke(px, BY_CATEGORY, INK, dash, false)
        }
    }
}

pub(crate) use crate::drawing_plane::GRID_PAST;

/// From the lowest level or solid `look` shows to the highest.
/// The walls whose layers section or elevation `v` may cut between `first` and `last` along its line, by id: those near
/// the line in the lookup's tiles, by as much as a wall is thick, twice (its joins carry its layers past its ends).
fn section_walls<'a>(
    m: &'a Model,
    lookup: &crate::derived::Lookup,
    v: &Section,
    first: f64,
    last: f64,
) -> Vec<(Id, &'a crate::model::Wall)> {
    let u = (v.end - v.start).unit();
    let (a, b) = (v.start + u * first, v.start + u * last);
    let grow = 2.0 * m.types.wall.values().map(|t| t.thickness.abs()).fold(0.0, f64::max) + 10.0;
    let near = lookup.walls_near([a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)], grow);
    let walls: Vec<(Id, &crate::model::Wall)> = near.into_iter().filter_map(|id| Some((id, m.wall(id)?))).collect();
    // Its twin, which tests hold it to: no other wall's layer lines cross the line there.
    #[cfg(test)]
    for (&id, e) in &m.elements {
        if let Element::Wall(_) = e
            && !walls.iter().any(|(w, _)| *w == id)
        {
            for line in walls::layer_lines(m, id) {
                for seg in line.windows(2) {
                    let &[p, q] = seg else { continue };
                    let crosses = geom::line_intersection(v.start, v.end, p, q)
                        .filter(|x| geom::dist_to_segment(*x, p, q) < 1e-6)
                        .is_some_and(|x| (first - 1e-6..=last + 1e-6).contains(&(x - v.start).dot(u)));
                    assert!(!crosses, "wall {id}'s layers cross the section's line, and it isn't among the walls near it");
                }
            }
        }
    }
    walls
}

/// Bounds of external data used by cached level/model extents. Names and floating
/// point bits suffice: no scan points, drawing entities or old models are retained.
struct ExtentSources {
    clouds: Vec<(String, [[u64; 3]; 2])>,
    cads: Vec<(String, Option<[[u64; 2]; 2]>)>,
}

impl ExtentSources {
    fn cloud(cloud: &crate::cloud::Cloud) -> [[u64; 3]; 2] {
        let (lo, hi) = cloud.bounds();
        [lo.map(f64::to_bits), hi.map(f64::to_bits)]
    }

    fn cad(cad: &crate::cad::Cad) -> Option<[[u64; 2]; 2]> {
        cad.bulk().map(|bounds| bounds.map(|p| [p.0.to_bits(), p.1.to_bits()]))
    }

    fn of(m: &Model) -> Self {
        Self {
            clouds: m.clouds.iter().map(|(name, cloud)| (name.clone(), Self::cloud(cloud))).collect(),
            cads: m.cads.iter().map(|(name, cad)| (name.clone(), Self::cad(cad))).collect(),
        }
    }

    fn is_of(&self, m: &Model) -> bool {
        self.clouds.len() == m.clouds.len()
            && self.cads.len() == m.cads.len()
            && self.clouds.iter().zip(&m.clouds).all(|((name, bounds), (current, cloud))| name == current && *bounds == Self::cloud(cloud))
            && self.cads.iter().zip(&m.cads).all(|((name, bounds), (current, cad))| name == current && *bounds == Self::cad(cad))
    }
}

/// Geometry inputs, without holding a model snapshot or old library data.
/// Weak allocation identities also detach on in-place library edits.
struct GeometryKey {
    elements: (u64, u64),
    types: crate::shared::Identity<crate::model::Types>,
    materials: crate::shared::Identity<std::collections::BTreeMap<String, crate::model::Material>>,
    families: crate::shared::Identity<std::collections::BTreeMap<String, crate::family::Family>>,
    language: crate::language::Language,
    extents: ExtentSources,
}

impl GeometryKey {
    fn of(m: &Model) -> Self {
        Self {
            elements: m.elements.state(),
            types: m.types.identity(),
            materials: m.materials.identity(),
            families: m.families.identity(),
            language: m.language,
            extents: ExtentSources::of(m),
        }
    }
    fn is_of(&self, m: &Model) -> bool {
        self.elements == m.elements.state()
            && self.types.is_of(&m.types)
            && self.materials.is_of(&m.materials)
            && self.families.is_of(&m.families)
            && self.language == m.language
            && self.extents.is_of(m)
    }
}

/// Structural counts for opt-in component-extrema preparation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PreparationStats {
    pub deferred_components: usize,
    /// Round runs whose tubes are made only for a view that needs them.
    pub deferred_runs: usize,
    pub resolved_components: usize,
}

/// A snapshot's section/elevation geometry, component extrema or deferred envelopes,
/// and exact model extent. `new` prepares the full oracle; `new_deferred` can resolve
/// supported component extrema lazily when fitting or datum queries need them.
pub struct SectionWork {
    /// Elements and geometry-definition identities; stale work is rebuilt even after a library-only edit.
    of: GeometryKey,
    /// What the phase of the view it was made for makes of the model's geometry: whole for a view that shows every element's
    /// phase. It holds every element, also those the view leaves out, which its look hides.
    phased: crate::graphics::Phased,
    solids: view3d::PreparedSolids,
    ranges: std::collections::HashMap<Id, std::ops::Range<usize>>,
    placed: Vec<(Id, Vec<[f64; 3]>)>,
    /// Each element's box (as `placed` lists them, by id).
    boxes: Vec<Option<[[f64; 3]; 2]>>,
    extent: std::sync::OnceLock<[P2; 2]>,
    /// Beside `placed`, by place, not by id: a framing query asks of every element, and a hash each would cost more than
    /// the components' points it saves. Empty when nothing is deferred.
    deferred: Vec<Option<std::sync::OnceLock<Vec<[f64; 3]>>>>,
    deferred_components: usize,
    deferred_runs: usize,
    resolved: std::sync::atomic::AtomicUsize,
    /// Where its elements are, to find what an edit reaches: made for the first edit it is brought up to date by, and kept.
    near: Option<section_again::Near>,
    /// Which state of the work this is: one of its own, given anew by each edit it is brought up to date by.
    generation: u64,
    /// The last edit it was brought up to date by: from which state, and what it made again.
    edit: Option<section_again::Edit>,
}

/// A work's next state's number ([`SectionWork::generation`]).
fn next_generation() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

impl SectionWork {
    pub fn new(m: &Model) -> Self {
        Self::new_phased(m, Default::default())
    }

    /// The work section or elevation `view` is drawn from: what its phase leaves out cuts nothing, and each floor's composition
    /// is its phase's.
    pub fn new_for_view(m: &Model, view: impl Key) -> Self {
        Self::new_phased(m, crate::graphics::Phased::in_view(m, view))
    }

    /// Whether this is the work of `m` that view `view` is drawn from.
    pub fn serves(&self, m: &Model, view: impl Key) -> bool {
        self.is_of(m) && self.phased == crate::graphics::Phased::in_view(m, view)
    }

    fn new_phased(m: &Model, phased: crate::graphics::Phased) -> Self {
        let made = view3d::solids_and_extremes_cancellable(m, Some(&phased), &|| false).unwrap_or_default();
        Self::from_geometry(m, phased, made)
    }

    /// The work of model `m`'s solids and extremes `made`, as `phased` has them.
    fn from_geometry(m: &Model, phased: crate::graphics::Phased, (solids, placed, boxes): view3d::Made) -> Self {
        let solids = view3d::PreparedSolids::Owned(solids);
        // Each element's solids lie together, in the order of the elements.
        let mut ranges: std::collections::HashMap<Id, std::ops::Range<usize>> = std::collections::HashMap::new();
        for (i, s) in solids.iter().enumerate() {
            ranges.entry(s.owner()).and_modify(|r| r.end = i + 1).or_insert(i..i + 1);
        }
        SectionWork {
            of: GeometryKey::of(m),
            phased,
            solids,
            ranges,
            placed,
            boxes,
            extent: std::sync::OnceLock::new(),
            deferred: Default::default(),
            deferred_components: 0,
            deferred_runs: 0,
            resolved: Default::default(),
            near: None,
            generation: next_generation(),
            edit: None,
        }
    }

    /// Cooperative geometry preparation. No partial work is returned.
    pub fn new_cancellable(m: &Model, cancelled: &(dyn Fn() -> bool + Sync)) -> Option<Self> {
        Self::new_phased_cancellable(m, Default::default(), cancelled)
    }

    /// Cooperative [`Self::new_for_view`].
    pub fn new_for_view_cancellable(m: &Model, view: impl Key, cancelled: &(dyn Fn() -> bool + Sync)) -> Option<Self> {
        Self::new_phased_cancellable(m, crate::graphics::Phased::in_view(m, view), cancelled)
    }

    fn new_phased_cancellable(m: &Model, phased: crate::graphics::Phased, cancelled: &(dyn Fn() -> bool + Sync)) -> Option<Self> {
        let (solids, placed, boxes) = view3d::solids_and_extremes_cancellable(m, Some(&phased), cancelled)?;
        Self::assembled_cancellable(m, phased, view3d::PreparedSolids::Owned(solids), placed, boxes, cancelled)
    }

    /// Opt-in envelope preparation. Exact extrema are resolved only when a fitting
    /// or datum query needs them; `new` remains the full-computation oracle.
    pub fn new_deferred(m: &Model) -> Self {
        Self::new_deferred_cancellable(m, &|| false).unwrap_or_else(|| Self::new(m))
    }

    /// Cooperative [`Self::new_deferred`]. The lazy queries are cancellable too
    /// ([`section_fit_cancellable`], [`SectionOverlay::new_cancellable`]): a cancelled one
    /// leaves each component's extrema whole or unresolved, and the model's extent unset.
    pub fn new_deferred_cancellable(m: &Model, cancelled: &(dyn Fn() -> bool + Sync)) -> Option<Self> {
        Self::new_deferred_phased_cancellable(m, Default::default(), cancelled)
    }

    /// [`Self::new_deferred_cancellable`], of what section or elevation `view` is drawn from ([`Self::new_for_view`]).
    pub fn new_deferred_for_view_cancellable(m: &Model, view: impl Key, cancelled: &(dyn Fn() -> bool + Sync)) -> Option<Self> {
        Self::new_deferred_phased_cancellable(m, crate::graphics::Phased::in_view(m, view), cancelled)
    }

    fn new_deferred_phased_cancellable(m: &Model, phased: crate::graphics::Phased, cancelled: &(dyn Fn() -> bool + Sync)) -> Option<Self> {
        let ((solids, placed, boxes), deferred) = view3d::solids_and_extremes_deferred(m, Some(&phased), cancelled)?;
        let mut work = Self::assembled_cancellable(m, phased, view3d::PreparedSolids::Owned(solids), placed, boxes, cancelled)?;
        for ((id, _), d) in work.placed.iter().zip(&deferred) {
            match m.elements.get(*id) {
                Some(Element::Component(_)) if *d => work.deferred_components += 1,
                _ if *d => work.deferred_runs += 1,
                _ => {}
            }
        }
        if work.deferred_components + work.deferred_runs > 0 {
            work.deferred = deferred.into_iter().map(|d| d.then(std::sync::OnceLock::new)).collect();
        }
        (!cancelled()).then_some(work)
    }

    pub fn preparation_stats(&self) -> PreparationStats {
        PreparationStats {
            deferred_components: self.deferred_components,
            deferred_runs: self.deferred_runs,
            resolved_components: self.resolved.load(std::sync::atomic::Ordering::Relaxed),
        }
    }

    pub(crate) fn from_prepared_cancellable(
        m: &Model,
        (solids, placed, boxes): view3d::PreparedMade,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Option<Self> {
        Self::assembled_cancellable(m, Default::default(), view3d::PreparedSolids::Cached(solids), placed, boxes, cancelled)
    }

    fn assembled_cancellable(
        m: &Model,
        phased: crate::graphics::Phased,
        solids: view3d::PreparedSolids,
        placed: Vec<(Id, Vec<[f64; 3]>)>,
        boxes: Vec<Option<[[f64; 3]; 2]>>,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Option<Self> {
        if cancelled() {
            return None;
        }
        let mut ranges: std::collections::HashMap<Id, std::ops::Range<usize>> = std::collections::HashMap::new();
        for (i, s) in solids.iter().enumerate() {
            if i % 256 == 0 && cancelled() {
                return None;
            }
            ranges.entry(s.owner()).and_modify(|r| r.end = i + 1).or_insert(i..i + 1);
        }
        Some(SectionWork {
            of: GeometryKey::of(m),
            phased,
            solids,
            ranges,
            placed,
            boxes,
            extent: std::sync::OnceLock::new(),
            deferred: Default::default(),
            deferred_components: 0,
            deferred_runs: 0,
            resolved: Default::default(),
            near: None,
            generation: next_generation(),
            edit: None,
        })
    }

    /// The box of element `id`: `placed` lists elements as the model does, by id. None tells a caller nothing of where it is.
    fn box_of(&self, id: Id) -> Option<&[[f64; 3]; 2]> {
        let at = self.placed.binary_search_by_key(&id, |(id, _)| *id).ok()?;
        self.boxes.get(at)?.as_ref()
    }

    /// The cell of what `placed` holds at `at`, if its points are deferred.
    fn cell(&self, at: usize) -> Option<&std::sync::OnceLock<Vec<[f64; 3]>>> {
        self.deferred.get(at)?.as_ref()
    }

    fn known_points<'s>(&'s self, at: usize, points: &'s Vec<[f64; 3]>) -> Option<&'s Vec<[f64; 3]>> {
        match self.cell(at) {
            Some(cell) => cell.get(),
            None => Some(points),
        }
    }

    fn points<'s, 'm>(
        &'s self,
        m: &'m Model,
        (at, id): (usize, Id),
        points: &'s Vec<[f64; 3]>,
        components: &mut crate::component_geometry::Components<'m>,
    ) -> &'s Vec<[f64; 3]> {
        let Some(cell) = self.cell(at) else { return points };
        cell.get_or_init(|| {
            let points = m.elements.get(id).map_or_else(Vec::new, |e| view3d::lazy_points(m, id, e, components));
            self.resolved.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            points
        })
    }

    fn deferred_heights(&self, m: &Model, look: &Look, cancelled: &(dyn Fn() -> bool + Sync)) -> Option<(f64, f64)> {
        let mut out = m.levels().iter().map(|(_, level)| level.elevation).fold((f64::MAX, f64::MIN), |(lo, hi), z| (lo.min(z), hi.max(z)));
        for (i, ((id, _), bounds)) in self.placed.iter().zip(&self.boxes).enumerate() {
            if i % 256 == 0 && cancelled() {
                return None;
            }
            if self.cell(i).is_none()
                && look.shows(*id)
                && let Some([lo, hi]) = bounds
            {
                out = (out.0.min(lo[2]), out.1.max(hi[2]));
            }
        }
        let mut components = crate::component_geometry::Components::new(m);
        for (at, ((id, points), bounds)) in self.placed.iter().zip(&self.boxes).enumerate() {
            if self.cell(at).is_some() && bounds.is_none_or(|[lo, hi]| lo[2] < out.0 || hi[2] > out.1) && look.shows(*id) {
                if cancelled() {
                    return None;
                }
                for p in self.points(m, (at, *id), points, &mut components) {
                    out = (out.0.min(p[2]), out.1.max(p[2]));
                }
            }
        }
        Some(if out.0 <= out.1 { out } else { (0.0, 3000.0) })
    }

    /// Whether every geometry source still belongs to the same immutable definitions.
    fn is_of(&self, m: &Model) -> bool {
        self.of.is_of(m)
    }

    /// The solids `look` shows, but the components'.
    #[cfg(test)]
    fn shown<'a>(&'a self, look: &'a Look) -> impl Iterator<Item = &'a view3d::Solid> + 'a {
        self.solids.iter().filter(|s| s.seen_in(look))
    }

    /// The lowest and highest of each element `look` shows: its box's, which are its points'.
    fn heights<'a>(&'a self, look: &'a Look) -> impl Iterator<Item = (f64, f64)> + 'a {
        self.placed.iter().zip(&self.boxes).filter(|((id, _), _)| look.shows(*id)).filter_map(|(_, b)| b.map(|[lo, hi]| (lo[2], hi[2])))
    }

    /// The least and the most of `along` (a measure linear in plan, as far along a line) over the points of every element
    /// `look` shows: of the elements whose boxes reach past what another surely reaches, their points. Of a box, `along` is
    /// the most at one of its corners, which no point inside it passes, its sums rounded as they are.
    fn along_range(
        &self,
        m: &Model,
        look: &Look,
        along: impl Fn(P2) -> f64 + Sync,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Option<(f64, f64)> {
        use rayon::prelude::*;
        // Each element the look shows, with how far along its box reaches; on every core, the same list.
        #[allow(clippy::type_complexity)]
        let shown: Vec<(usize, Id, &Vec<[f64; 3]>, (f64, f64))> = self
            .placed
            .par_iter()
            .zip(self.boxes.par_iter())
            .enumerate()
            .with_min_len(4096)
            .filter(|(_, ((id, _), _))| look.shows(*id))
            .map(|(i, ((id, p), b))| {
                let reach = b.map_or((f64::NEG_INFINITY, f64::INFINITY), |[lo, hi]| {
                    let xs = [P2(lo[0], lo[1]), P2(hi[0], lo[1]), P2(hi[0], hi[1]), P2(lo[0], hi[1])].map(&along);
                    let (a, z) = xs.iter().fold((f64::MAX, f64::MIN), |(a, z), x| (a.min(*x), z.max(*x)));
                    // Not finite numbers: asked of its points.
                    if a.is_finite() && z.is_finite() { (a, z) } else { (f64::NEG_INFINITY, f64::INFINITY) }
                });
                (i, *id, p, reach)
            })
            .collect();
        if cancelled() {
            return None;
        }
        // What some point surely reaches: each element's first point.
        let first = |at, p| self.known_points(at, p).and_then(|p| p.first()).map(|q| along(P2(q[0], q[1]))).filter(|x| !x.is_nan());
        let (least, most) = shown
            .par_iter()
            .with_min_len(4096)
            .filter_map(|(at, _, p, _)| first(*at, p))
            .fold(|| (f64::MAX, f64::MIN), |(a, z), x| (a.min(x), z.max(x)))
            .reduce(|| (f64::MAX, f64::MIN), |(a, z), (b, y)| (a.min(b), z.max(y)));
        let mut out = (f64::MAX, f64::MIN);
        let mut components = crate::component_geometry::Components::new(m);
        for (at, id, p, (a, z)) in &shown {
            if *a <= least || *z >= most {
                if cancelled() {
                    return None;
                }
                for q in self.points(m, (*at, *id), p, &mut components) {
                    let x = along(P2(q[0], q[1]));
                    out = (out.0.min(x), out.1.max(x));
                }
            }
        }
        Some(out)
    }

    /// What the levels of `m`, the model it was made of, stretch over in plan.
    pub(crate) fn level_extent(&self, m: &Model) -> Option<[P2; 2]> {
        self.extent(m, &|| false)
    }

    /// [`Model::model_extent`] of `m`, the model it was made of.
    /// Kept only when it is whole: a query cancelled part of the way sets nothing.
    fn extent(&self, m: &Model, cancelled: &(dyn Fn() -> bool + Sync)) -> Option<[P2; 2]> {
        if let Some(extent) = self.extent.get() {
            return Some(*extent);
        }
        // Each box's lowest and highest corners in plan: the least and most of its points either way.
        let extent = if self.deferred.is_empty() {
            m.model_extent_of(self.boxes.iter().flatten().flat_map(|[lo, hi]| [P2(lo[0], lo[1]), P2(hi[0], hi[1])]))
        } else {
            let look = Look::default();
            let (x0, x1) = self.along_range(m, &look, |p| p.0, cancelled)?;
            let (y0, y1) = self.along_range(m, &look, |p| p.1, cancelled)?;
            m.model_extent_of([P2(x0, y0), P2(x1, y1)].into_iter().filter(|_| x0 <= x1 && y0 <= y1))
        };
        // Its twin, which tests hold it to: of every solid's corners.
        #[cfg(test)]
        if twins() && self.phased.is_whole() {
            assert_eq!(extent, m.model_extent(), "the model's extent from the components' farthest points");
        }
        Some(*self.extent.get_or_init(|| extent))
    }
}

fn heights(m: &Model, w: &SectionWork, look: &Look, cancelled: &(dyn Fn() -> bool + Sync)) -> Option<(f64, f64)> {
    let of = |solids: &mut dyn Iterator<Item = (f64, f64)>| {
        let zs = m.levels().into_iter().map(|(_, l)| l.elevation).chain(solids.flat_map(|(a, b)| [a, b]));
        let (lo, hi) = zs.fold((f64::MAX, f64::MIN), |(lo, hi), z| (lo.min(z), hi.max(z)));
        if lo <= hi { (lo, hi) } else { (0.0, 3000.0) }
    };
    let found = if w.deferred.is_empty() { of(&mut w.heights(look)) } else { w.deferred_heights(m, look, cancelled)? };
    // Its twin, which tests hold it to: of every solid the look shows.
    #[cfg(test)]
    if twins() {
        assert_eq!(
            found,
            of(&mut view3d::solids_phased(m, &w.phased).iter().filter(|s| look.shows(s.owner())).map(|s| s.heights())),
            "a view's heights"
        );
    }
    Some(found)
}

/// The crop region of view `id` as it shows: a cropped plan's corners; a cropped section's or
/// elevation's line, along it, and its crop's heights. None for a view that isn't cropped, or
/// another element.
pub fn crop_region(m: &Model, id: impl Key) -> Option<[P2; 2]> {
    match m.elements.get(id)? {
        Element::Level(l) => l.crop,
        Element::PlanView(v) => v.crop,
        Element::Section(v) | Element::Elevation(v) => v.crop.map(|[bottom, top]| [P2(0.0, bottom), P2(v.start.dist(v.end), top)]),
        Element::DetailView(v) => Some(v.region),
        _ => None,
    }
}

/// The heights section or elevation `id` would crop to: all of the model's, as far as its grids
/// reach past them.
pub(crate) fn section_heights(m: &Model, id: impl Key) -> [f64; 2] {
    let (lo, hi) = heights(m, &SectionWork::new_for_view(m, id), &Look::of(m, id), &|| false).unwrap_or((0.0, 3000.0));
    [lo - GRID_PAST, hi + GRID_PAST]
}

/// How far along its line, from its start, section or elevation `v` shows: cropped, from its start
/// to its end; else as far as anything it shows reaches (what lies beyond its line, its levels and
/// its grids), and its line.
fn span(m: &Model, w: &SectionWork, v: &Section, look: &Look, cancelled: &(dyn Fn() -> bool + Sync)) -> Option<(f64, f64)> {
    let len = v.start.dist(v.end);
    if v.crop.is_some() {
        return Some((0.0, len));
    }
    let u = (v.end - v.start).unit();
    let along = |q: P2| (q - v.start).dot(u);
    let (least, most) = w.along_range(m, look, along, cancelled)?;
    // Nothing shown, nothing found: no reach of its own.
    let solids = [least, most].into_iter().filter(|_| least <= most);
    // Its twin, which tests hold it to: every corner of every solid the look shows, as far along the line.
    #[cfg(test)]
    if twins() {
        let fold = |xs: &mut dyn Iterator<Item = f64>| xs.fold((f64::MAX, f64::MIN), |(lo, hi), x| (lo.min(x), hi.max(x)));
        let every = view3d::solids_phased(m, &w.phased);
        let all = fold(&mut every.iter().filter(|s| look.shows(s.owner())).flat_map(|s| s.corners()).map(|p| along(P2(p[0], p[1]))));
        assert_eq!((least, most), all, "how far along its line a view's solids reach");
    }
    let levels = level_spans(m, w, v, look, cancelled)?.into_iter().flat_map(|(_, a, b)| [a, b]);
    let lookup = m.lookup();
    let grids = lookup.grids().filter(|id| look.shows(*id)).filter_map(|id| match m.elements.get(id) {
        Some(Element::Grid(g)) => geom::line_intersection(v.start, v.end, g.start, g.end).map(along),
        _ => None,
    });
    Some(solids.chain(levels).chain(grids).fold((0.0, len), |(lo, hi), x| (lo.min(x), hi.max(x))))
}

/// Where level `level` ends in section or elevation `view`, along its line from its start: its near
/// end and its far one, as far as the view shows. None where it doesn't show it.
pub fn level_ends(m: &Model, level: impl Key, view: impl Key) -> Option<(f64, f64)> {
    let v = m.section_geometry(view)?;
    let look = Look::of(m, view);
    let w = SectionWork::new_for_view(m, view);
    let (first, last) = span(m, &w, &v, &look, &|| false)?;
    let level = m.elements.id(level)?;
    let (_, a, b) = level_spans(m, &w, &v, &look, &|| false)?.into_iter().find(|(id, ..)| *id == level)?;
    let (a, b) = (a.max(first), b.min(last));
    (a < b).then_some((a, b))
}

fn section_level_ends(
    m: &Model,
    work: &SectionWork,
    id: Id,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Option<std::collections::BTreeMap<Id, (f64, f64)>> {
    let Some(v) = m.section_geometry(id) else { return Some(Default::default()) };
    let look = Look::of(m, id);
    let (first, last) = span(m, work, &v, &look, cancelled)?;
    let spans = level_spans(m, work, &v, &look, cancelled)?;
    Some(
        spans
            .into_iter()
            .filter_map(|(level, a, b)| {
                let (a, b) = (a.max(first), b.min(last));
                (a < b).then_some((level, (a, b)))
            })
            .collect(),
    )
}

/// The levels section or elevation `v` sees, each from how far along its line to how far: where
/// its extent lies, past its line (within its depth).
fn level_spans(m: &Model, w: &SectionWork, v: &Section, look: &Look, cancelled: &(dyn Fn() -> bool + Sync)) -> Option<Vec<(Id, f64, f64)>> {
    let u = (v.end - v.start).unit();
    let past = |q: P2| (q - v.start).dot(v.looking());
    let mut spans = Vec::new();
    for (id, l) in m.levels().into_iter().filter(|(id, _)| look.shows(*id)) {
        let [lo, hi] = match l.extent {
            Some(extent) => extent,
            None => w.extent(m, cancelled)?,
        };
        let corners = [lo, P2(hi.0, lo.1), hi, P2(lo.0, hi.1)];
        let (first_past, last_past) = corners.iter().fold((f64::MAX, f64::MIN), |(a, b), q| (a.min(past(*q)), b.max(past(*q))));
        // It shows where the level reaches into the band: past the near clip and before the far one.
        if last_past < v.near.unwrap_or(0.0) - TOL || v.depth.is_some_and(|d| first_past > d) {
            continue;
        }
        let (a, b) = corners.iter().fold((f64::MAX, f64::MIN), |(a, b), q| (a.min((*q - v.start).dot(u)), b.max((*q - v.start).dot(u))));
        spans.push((id, a, b));
    }
    Some(spans)
}

/// The heights a section or elevation shows: its crop's, else all of the model's.
fn shown_heights(m: &Model, w: &SectionWork, v: &Section, look: &Look, cancelled: &(dyn Fn() -> bool + Sync)) -> Option<(f64, f64)> {
    match v.crop {
        Some([bottom, top]) => Some((bottom, top)),
        None => heights(m, w, look, cancelled),
    }
}

/// The view section or elevation `id` fits into `width` x `height` px: along its line from its
/// start, and up, with room for its levels' names and its grids' bubbles, which are as big as its
/// scale makes them.
pub fn section_fit(m: &Model, id: impl Key, width: u32, height: u32) -> View {
    section_fit_with(m, &SectionWork::new_for_view(m, id), id, width, height)
}

/// Fit a section using work retained with the same immutable model snapshot.
pub fn section_fit_with(m: &Model, work: &SectionWork, id: impl Key, width: u32, height: u32) -> View {
    section_fit_cancellable(m, work, id, width, height, &|| false).unwrap_or_else(|| fit(&[], width, height, m.units.default_scale()))
}

/// [`section_fit_with`] on a worker: None only when cancelled, between components' extrema. What isn't a section still has
/// its empty frame.
pub fn section_fit_cancellable(
    m: &Model,
    work: &SectionWork,
    id: impl Key,
    width: u32,
    height: u32,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Option<View> {
    if cancelled() {
        return None;
    }
    if !work.serves(m, id) {
        let fresh = SectionWork::new_for_view_cancellable(m, id, cancelled)?;
        return section_fit_cancellable(m, &fresh, id, width, height, cancelled);
    }
    if m.section_geometry(id).is_none() {
        return Some(fit(&[], width, height, m.units.default_scale()));
    }
    let bare = section_bare(m, work, id, cancelled)?;
    let [lo, hi] = revision_clouds::fit_around(m, m.guid(id), 0.0, Some(bare)).unwrap_or(bare);
    let (n, room) = (scale_of(m, id), HeadRoom::of(m, id));
    // The margins its annotation crop keeps round it. A detail of a section is seen from its region's start, which its
    // annotation isn't.
    let shift = match m.elements.get(id) {
        Some(Element::DetailView(v)) => P2(v.region[0].0, 0.0),
        _ => P2(0.0, 0.0),
    };
    let (alo, ahi) = annotation_area(m, id).map_or((lo, hi), |a| (a.lo - shift, a.hi - shift));
    let extent = |scale: f64| {
        let [lo, hi] = room.round([lo, hi], f64::from(annotation_of(n, scale)) / scale);
        [P2(lo.0.min(alo.0), lo.1.min(alo.1)), P2(hi.0.max(ahi.0), hi.1.max(ahi.1))]
    };
    Some(fit_by(extent, width, height, n))
}

/// What section or elevation `id` shows, along its line and up, at `scale` px per mm, its annotation `k` times the size it is
/// laid out at: from its start to its end, past its lowest and highest heights, with room at each side for the widest level
/// head there.
pub(crate) fn section_extent(m: &Model, w: &SectionWork, id: impl Key, scale: f64, k: f32) -> Option<[P2; 2]> {
    let id = m.guid(id);
    let bare = section_extent_bare(m, w, id)?;
    let shown = revision_clouds::fit_around(m, id, 0.0, Some(bare)).unwrap_or(bare);
    Some(HeadRoom::of(m, id).round(shown, f64::from(k) / scale))
}

/// [`section_extent`] without the room of its level heads: the same at every scale.
pub(crate) fn section_extent_bare(m: &Model, w: &SectionWork, id: impl Key) -> Option<[P2; 2]> {
    section_bare(m, w, id, &|| false)
}

/// What cropped section or elevation `id` takes on paper at `scale` px per mm, along its line and up: its crop is its middle,
/// with as much room either side for the heads of the levels in it, and over and under it for the grids that run past it
/// ([`grids_past`]). None for one not cropped.
pub(crate) fn section_crop_on_paper(m: &Model, id: impl Key, scale: f64) -> Option<[P2; 2]> {
    let v = m.section_geometry(id)?;
    let [bottom, top] = v.crop?;
    let past = grids_past(m, id);
    let bare = [P2(0.0, bottom - past), P2(v.start.dist(v.end), top + past)];
    let more = HeadRoom::in_crop(m, id).evened(1.0 / scale, bare);
    Some([bare[0] - more, bare[1] + more])
}

/// How far over and under what section or elevation `id` shows its frame leaves room for grids: cropped, only where it shows one.
pub(crate) fn grids_past(m: &Model, id: impl Key) -> f64 {
    let Some(v) = m.section_geometry(id) else { return 0.0 };
    let shown = v.crop.is_none() || section_grids(m, &v, &Look::of(m, id), (0.0, v.start.dist(v.end))).next().is_some();
    if shown { GRID_PAST } else { 0.0 }
}

/// The grids section or elevation `v` shows between `first` and `last` along its line, each with how far along it stands:
/// those across its line that reach into its band (past its near clip, within its depth).
fn section_grids<'a>(
    m: &'a Model,
    v: &'a Section,
    look: &'a Look,
    (first, last): (f64, f64),
) -> impl Iterator<Item = (Id, &'a Grid, f64)> + 'a {
    let u = (v.end - v.start).unit();
    let past = |q: P2| (q - v.start).dot(v.looking());
    let grids: Vec<Id> = m.lookup().grids().filter(|id| look.shows(*id)).collect();
    grids.into_iter().filter_map(move |id| {
        let Some(Element::Grid(g)) = m.elements.get(id) else { return None };
        let along = (geom::line_intersection(v.start, v.end, g.start, g.end)? - v.start).dot(u);
        let seen = past(g.start).max(past(g.end)) >= v.near.unwrap_or(0.0) - TOL
            && v.depth.is_none_or(|far| past(g.start).min(past(g.end)) <= far)
            && (first..=last).contains(&along);
        seen.then_some((id, g, along))
    })
}

/// Section or elevation `id` along its line, past its lowest and highest heights: all it shows but the names of its levels.
/// Cropped, from its start to its end; else as far as anything it shows reaches, its pictures too.
fn section_bare(m: &Model, w: &SectionWork, id: impl Key, cancelled: &(dyn Fn() -> bool + Sync)) -> Option<[P2; 2]> {
    let v = m.section_geometry(id)?;
    let look = Look::of(m, id);
    let ((lo, hi), (first, last)) = (shown_heights(m, w, &v, &look, cancelled)?, span(m, w, &v, &look, cancelled)?);
    let mut out = [P2(first, lo - GRID_PAST), P2(last, hi + GRID_PAST)];
    if v.crop.is_none()
        && let Some(id) = m.elements.id(id)
    {
        // A sky over the roof, a tree beside it: its pictures whole.
        for [a, b] in section_images(m, id, &look).filter_map(|(_, im)| im.bounds(m)) {
            out = [P2(out[0].0.min(a.0), out[0].1.min(a.1)), P2(out[1].0.max(b.0), out[1].1.max(b.1))];
        }
    }
    Some(out)
}

/// The room a section's or an elevation's level heads take round what it shows, as they are laid out at.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct HeadRoom {
    /// Past the start of its line and past its end, px: the widest head at that side; 0 where none stands.
    sides: [f32; 2],
    /// The heads a jog moved: their level's height, and from there the top and the bottom of what they draw, px up.
    jogged: Vec<(f64, f64, f64)>,
}

impl HeadRoom {
    /// The room of the levels of view `id`, found without its solids.
    pub(crate) fn of(m: &Model, id: impl Key) -> HeadRoom {
        Self::of_levels(m, id, |_, _| true)
    }

    /// The room of the levels that cropped view `id` shows in its crop.
    pub(crate) fn in_crop(m: &Model, id: impl Key) -> HeadRoom {
        let look = Look::of(m, id);
        let crop = m.section_geometry(id).and_then(|v| v.crop);
        Self::of_levels(m, id, |level, l| look.shows(level) && crop.is_none_or(|[lo, hi]| (lo..=hi).contains(&l.elevation)))
    }

    /// The room of the levels of view `id` that `keep` keeps.
    fn of_levels(m: &Model, id: impl Key, keep: impl Fn(Id, &crate::model::Level) -> bool) -> HeadRoom {
        let scale = scale_of(m, id);
        let v = m.section_geometry(id);
        let mut room = HeadRoom { sides: [0.0; 2], jogged: Vec::new() };
        for (level, l) in m.levels().into_iter().filter(|(level, l)| keep(*level, l)) {
            let t = m.level_type(l);
            let ends = v.as_ref().and_then(|v| v.level_heads.get(&m.guid(level))).copied().unwrap_or_default();
            let [left, right] = End::ALL.map(|end| ends.shows(&t, end));
            if !left && !right {
                continue;
            }
            // A little past the lettering, so that it never touches the edge.
            let width = head_width(m, l, &t, scale) + 12.0;
            for (side, on) in room.sides.iter_mut().zip([left, right]) {
                if on {
                    *side = side.max(width);
                }
            }
            let cropped = v.as_ref().and_then(|v| v.crop).is_some_and(|[lo, hi]| !(lo..=hi).contains(&l.elevation));
            for jog in End::ALL.into_iter().filter_map(|end| ends.jog(&t, end)).filter(|_| !cropped) {
                let (above, below) = crate::level_heads::reach(m, l, &t, scale);
                room.jogged.push((l.elevation, (jog.up + above) * sheet::DENSITY, (jog.up - below) * sheet::DENSITY));
            }
        }
        room
    }

    /// The box `lo` to `hi` with this room round it, a pixel of a head being `per_px` mm of the model.
    pub(crate) fn round(&self, [lo, hi]: [P2; 2], per_px: f64) -> [P2; 2] {
        let [left, right] = self.sides.map(|px| f64::from(px) * per_px);
        let (bottom, top) = self
            .jogged
            .iter()
            .fold((lo.1, hi.1), |(bottom, top), (z, above, below)| (bottom.min(z + below * per_px), top.max(z + above * per_px)));
        [P2(lo.0 - left, bottom), P2(hi.0 + right, top)]
    }

    /// This room as much on both sides of the box `bare`, and as much over it as under it: how far it goes out along and up.
    pub(crate) fn evened(&self, per_px: f64, bare: [P2; 2]) -> P2 {
        let [lo, hi] = self.round(bare, per_px);
        P2((bare[0].0 - lo.0).max(hi.0 - bare[1].0), (bare[0].1 - lo.1).max(hi.1 - bare[1].1))
    }

    /// Whether a jog takes a head up or down: only then may the room reach past what the view shows.
    pub(crate) fn jogs(&self) -> bool {
        !self.jogged.is_empty()
    }
}

/// The heights the box round section or elevation `id` spans, before its heads' room.
pub(crate) fn section_span_heights(m: &Model, w: &SectionWork, id: impl Key) -> Option<(f64, f64)> {
    let v = m.section_geometry(id)?;
    let (lo, hi) = shown_heights(m, w, &v, &Look::of(m, id), &|| false)?;
    Some((lo - GRID_PAST, hi + GRID_PAST))
}

/// How wide level `l`'s head is past the end of its line in a view at 1 : `scale`, px as it is laid out at.
fn head_width(m: &Model, l: &crate::model::Level, t: &crate::elevation_types::LevelType, scale: f64) -> f32 {
    if t.symbol == crate::elevation_types::LevelSymbol::AnnotationFamily
        && t.heading.family.is_some()
        && let Some(family) = m.heading_family(&t.heading)
        && let Ok(values) = m.heading_values(&t.heading, &level_values(m, l, scale), &m.level_heading_text(l))
        && let Ok(Some([lo, hi])) = crate::family::annotation::bounds(m, family, &values)
    {
        let width = (hi.0 - lo.0) as f32;
        let width = if family.paper_scale() { width } else { width / scale as f32 };
        let offset = t.heading.family.as_ref().map_or(0.0, |f| f.offset[0].abs()) as f32;
        return width * sheet::DENSITY as f32 + offset;
    }
    let tt = crate::elevation_types::ElevationLettering::lettering(t);
    let width = |text: &str| {
        let layout = crate::text::layout(&tt, text, &crate::text::styles(&tt, text, false, &[]));
        label_width(&layout, text, sheet::DENSITY as f32)
    };
    let marker = if matches!(t.symbol, crate::elevation_types::LevelSymbol::None | crate::elevation_types::LevelSymbol::AnnotationFamily) {
        0.0
    } else {
        t.symbol_size as f32
    };
    let text = if t.heading.label.is_some() {
        width(&m.level_heading_text(l))
    } else {
        let name = if t.show_name { width(&l.name) } else { 0.0 };
        name.max(width(&m.level_elevation_text(l)))
    };
    text + marker + t.heading.text_offset[0].abs() as f32
}

/// The camera that looks straight down on a plan drawn through `view`: what the tools that pick by a view's camera are given in
/// one. It keeps everything, whatever the plan cuts away.
pub fn plan_camera(view: &View) -> Camera {
    Camera {
        azimuth: -90.0 - view.angle,
        elevation: 90.0,
        scale: view.scale,
        target: [view.cx, view.cy, 0.0],
        width: view.width,
        height: view.height,
        lens: None,
        oblique: None,
    }
}

/// The camera, and what it keeps, that show what section or elevation `id` sees through `view`.
pub fn section_camera(m: &Model, id: impl Key, view: View) -> Option<(Camera, Clip)> {
    let v = m.section_geometry(id)?;
    let (u, back) = ((v.end - v.start).unit(), v.looking() * -1.0);
    let at = v.start + u * view.cx;
    let cam = Camera {
        azimuth: back.1.atan2(back.0).to_degrees(),
        elevation: 0.0,
        scale: view.scale,
        target: [at.0, at.1, view.cy],
        width: view.width,
        height: view.height,
        lens: None,
        oblique: None,
    };
    let column = |s: f64| f64::from(view.width) / 2.0 + (s - view.cx) * view.scale;
    let row = |z: f64| f64::from(view.height) / 2.0 - (z - view.cy) * view.scale;
    let rows = v.crop.map_or((f64::NEG_INFINITY, f64::INFINITY), |[bottom, top]| (row(top), row(bottom)));
    let columns = match v.crop {
        Some(_) => (column(0.0), column(v.start.dist(v.end))),
        None => (f64::NEG_INFINITY, f64::INFINITY),
    };
    // Its band starts `near` mm past its line, the way it looks, while a clip's depth is toward the camera: `far` is measured
    // from `near`, not from the line.
    let near = v.near.unwrap_or(0.0);
    let far = v.depth.map(|d| d - near);
    Some((cam, Clip { near: -near, far, x: columns, y: rows }))
}

#[cfg(test)]
thread_local! {
    static SECTION_TWINS: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

fn twins() -> bool {
    #[cfg(test)]
    return SECTION_TWINS.get();
    #[cfg(not(test))]
    false
}

#[cfg(test)]
pub(crate) fn without_twins<T>(f: impl FnOnce() -> T) -> T {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            SECTION_TWINS.set(self.0);
        }
    }
    let _restore = Restore(SECTION_TWINS.replace(false));
    f()
}

/// The chord tolerance and visible window shared by a section's picture, cut and picking.
fn section_fine_of(m: &Model, id: impl Key, view: View) -> Option<crate::component_geometry::SectionFine> {
    let (cam, clip) = section_camera(m, id, view)?;
    crate::component_geometry::section_fine(view.scale, &cam, &clip)
}

/// Which section drawings need a finer mesh than the reusable default section card.
pub fn section_needs_fine_cancellable(
    m: &Model,
    work: &SectionWork,
    id: Id,
    view: View,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Option<bool> {
    if !work.serves(m, id) {
        let fresh = SectionWork::new_for_view_cancellable(m, id, cancelled)?;
        return section_needs_fine_cancellable(m, &fresh, id, view, cancelled);
    }
    let Some(fine) = section_fine_of(m, id, view) else { return Some(false) };
    let look = Look::of(m, id);
    let mut components = crate::component_geometry::Components::for_section(m, Some(fine));
    for ((id, _), bounds) in work.placed.iter().zip(&work.boxes) {
        if cancelled() {
            return None;
        }
        if let Some(Element::Component(c)) = m.elements.get(*id)
            && look.shows(*id)
            && view3d::section_component_bounds(m, *id, *bounds, Some(fine))
                .is_none_or(|b| fine.1.meets((0..8).map(|k| std::array::from_fn(|axis| b[(k >> axis) & 1][axis]))))
            && components.fineness(c) != crate::family::Fineness::DEFAULT
        {
            return Some(true);
        }
    }
    Some(false)
}

/// Owners under `at` in the section's rendered pixel coordinates, including those its picture occludes.
pub fn section_pick_all(m: &Model, work: &SectionWork, id: Id, pixels: View, at: (f64, f64)) -> Vec<view3d::PickCandidate> {
    section_pick_all_of(m, work, id, pixels, pixels, at)
}

/// [`section_pick_all`] for a high-density picture of a section drawn through `view`.
pub fn section_pick_all_of(m: &Model, work: &SectionWork, id: Id, view: View, pixels: View, at: (f64, f64)) -> Vec<view3d::PickCandidate> {
    let Some((cam, clip)) = section_camera(m, id, pixels) else { return Vec::new() };
    if !work.serves(m, id) {
        return Vec::new();
    }
    let solids = (&work.solids, &work.ranges, &work.placed[..], &work.boxes[..]);
    Scene::section_pick_all(m, solids, (&cam, &clip, section_fine_of(m, id, view)), &Look::of(m, id), at)
}

/// The surface of element `owner` that section or elevation `id`, drawn through `view`, shows at pixel `at` of its picture
/// `pixels`: the nearest of its surfaces the view keeps, a wall's sweeps and a roof's fascias and gutters with it. What
/// tells which of those is under the pointer, and which of its faces: that one's name, as paint has it, empty where paint has no
/// name for it; none where the section cuts the element, which shows no face of it there.
pub fn section_surface(
    m: &Model,
    work: &SectionWork,
    id: Id,
    (view, pixels): (View, View),
    owner: Id,
    at: (f64, f64),
) -> Option<(view3d::Surface, Option<&'static str>)> {
    let (cam, clip) = section_camera(m, id, pixels)?;
    if !work.serves(m, id) {
        return None;
    }
    let solids = (&work.solids, &work.ranges, &work.placed[..], &work.boxes[..]);
    let on = Scene::section_face(m, solids, (&cam, &clip, section_fine_of(m, id, view)), &Look::of(m, id), owner, at)?;
    Some(on).filter(|(s, _)| s.at.iter().chain(&s.normal).all(|v| v.is_finite()))
}

/// Whether section `id` cuts something at pixel `at` of `pixels`: what shows there is the cut, whatever has a face just beyond it (the
/// mitred end of a wall that meets the one cut lies on that one's).
pub fn section_cuts_at(m: &Model, work: &SectionWork, id: Id, (view, pixels): (View, View), at: (f64, f64)) -> bool {
    let cut = |owner| section_surface(m, work, id, (view, pixels), owner, at).is_some_and(|(_, face)| face.is_none());
    let mut owners: Vec<Id> = section_pick_all_of(m, work, id, view, pixels, at).iter().map(|c| c.id).collect();
    owners.sort_unstable();
    owners.dedup();
    owners.into_iter().any(cut)
}

/// Whether a face painted with material `name` looks painted in a section or an elevation, which draws a surface's pattern and not its
/// colour or its picture.
pub fn paint_shows_in_section(m: &Model, name: &str) -> bool {
    m.materials.get(name).is_some_and(|x| surfaces::patterned(m, x))
}

/// Whether sections and elevations draw a surface's pattern, fill pattern `fill` of the project or else ready-made `pattern`: they draw
/// lines, so not one that fills solid, nor concrete's dots or insulation's zigzag. True of no pattern, which leaves nothing out.
pub fn pattern_shows_in_section(m: &Model, pattern: Pattern, fill: Option<&str>) -> bool {
    (fill.is_none() && pattern == Pattern::None) || surfaces::of_lines(m, fill, pattern).is_some()
}

/// What section or elevation `id` sees past its line through `view`, in hidden line: the
/// picture its cut, levels and grids ([`section`]) go over.
pub fn section_image(m: &Model, scene: &Scene, id: impl Key, view: View, tints: &[(Id, Rgb)]) -> Option<Image> {
    let (cam, clip) = section_camera(m, id, view)?;
    let look = Look::of(m, id);
    let detail = scan_detail_for(m, &cam, &look);
    let mut picture = scene.cut_detailed(&cam, &clip, tints, &look, &detail);
    surfaces::attach(m, scene, &look, &cam, &mut picture);
    Some(picture)
}

/// What section or elevation `id` sees past its line through `view`, in hidden line, as [`section_image`] draws it from
/// the whole scene: drawn from a scene of only what can show in it ([`Scene::section`]), the same to the pixel.
pub fn section_picture(m: &Model, id: impl Key, view: View, tints: &[(Id, Rgb)]) -> Option<Image> {
    section_picture_in(m, &SectionWork::new_for_view(m, id), id, view, tints)
}

/// [`section_picture`] and the drawing over it, [`section_over`], through `view`, the picture `pixels` (its view at the
/// screen's pixels): the whole model's work done once for both.
pub fn section_picture_and_over(m: &Model, id: Id, view: View, pixels: View, tints: &[(Id, Rgb)]) -> (Option<Image>, Drawing) {
    section_picture_and_over_with(m, &SectionWork::new_for_view(m, id), id, view, pixels, tints)
}

/// [`section_picture_and_over`] of `work`, which a front end keeps with model `m` (made again here if it is of another).
pub fn section_picture_and_over_with(
    m: &Model,
    work: &SectionWork,
    id: Id,
    view: View,
    pixels: View,
    tints: &[(Id, Rgb)],
) -> (Option<Image>, Drawing) {
    let fresh;
    let w = if work.serves(m, id) {
        work
    } else {
        fresh = SectionWork::new_for_view(m, id);
        &fresh
    };
    let picture = section_picture_of_in(m, w, id, view, pixels, tints);
    let drawing = section_in(m, w, id, view, annotation(m, id, view), scale_of(m, id), picture.as_ref());
    (picture, drawing)
}

/// A section picture using work retained with the supplied model snapshot.
pub fn section_picture_with(m: &Model, work: &SectionWork, id: Id, view: View, tints: &[(Id, Rgb)]) -> Option<Image> {
    if work.serves(m, id) { section_picture_in(m, work, id, view, tints) } else { section_picture(m, id, view, tints) }
}

/// What a section's picture was made of, kept to make the same picture again after an edit from it: the triangles of its scene,
/// and of which view, framing and state of the work.
pub struct SectionKept {
    tris: Vec<view3d::Tri>,
    id: Id,
    view: View,
    pixels: View,
    refined: bool,
    generation: u64,
    again: bool,
}

impl SectionKept {
    /// Whether its picture was made from the one before.
    pub fn again(&self) -> bool {
        self.again
    }

    /// How many triangles it holds.
    pub fn len(&self) -> usize {
        self.tris.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tris.is_empty()
    }
}

/// [`section_picture_cancellable`], from `kept`, what the picture before was made of, where it is of the same view and framing
/// and `work` was brought up to date from that picture's state by one edit: of what may show where on the screen the edit is,
/// the scene made again, and the rest kept ([`view3d::SectionAgain`]). With what this picture is made of, to keep.
pub fn section_picture_kept_cancellable(
    m: &Model,
    work: &SectionWork,
    (id, view): (Id, View),
    tints: &[(Id, Rgb)],
    kept: Option<SectionKept>,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Option<(Image, SectionKept)> {
    section_picture_kept_of_cancellable(m, work, (id, view, view), tints, kept, cancelled)
}

/// [`section_picture_kept_cancellable`] at the display's pixel density, with chords chosen at the drawing's scale.
pub fn section_picture_kept_of_cancellable(
    m: &Model,
    work: &SectionWork,
    (id, view, pixels): (Id, View, View),
    tints: &[(Id, Rgb)],
    kept: Option<SectionKept>,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Option<(Image, SectionKept)> {
    if cancelled() {
        return None;
    }
    if !work.serves(m, id) {
        return Some((
            section_picture_of_cancellable(m, work, id, view, pixels, tints, cancelled)?,
            SectionKept { tris: Vec::new(), id, view, pixels, refined: false, generation: 0, again: false },
        ));
    }
    let kept = kept.filter(|k| k.id == id && k.view == view && k.pixels == pixels);
    let refined = match &kept {
        Some(k) if k.generation == work.generation => k.refined,
        _ => section_needs_fine_cancellable(m, work, id, view, cancelled)?,
    };
    let fine = refined.then(|| section_fine_of(m, id, view)).flatten();
    let SceneKept { scene, cam, clip, look, again } = section_scene_kept(m, work, (id, view, pixels), fine, kept, cancelled)?;
    let detail = scan_detail_for(m, &cam, &look);
    let mut image = scene.cut_detailed_cancellable((&cam, &clip), tints, &look, cancelled, &detail);
    if cancelled() {
        return None;
    }
    surfaces::attach(m, &scene, &look, &cam, &mut image);
    // Its twin, which tests hold it to: the picture of the scene made whole.
    #[cfg(test)]
    {
        let solids = (&work.solids, &work.ranges, &work.placed[..], &work.boxes[..]);
        let whole = Scene::section(m, solids, (&cam, &clip, fine), (&look, scale_of(m, id)));
        let twin = whole.cut_detailed(&cam, &clip, tints, &look, &detail);
        if let Err(e) = image.same_as(&twin) {
            panic!("a section's picture from the one before an edit isn't the picture made whole: {e}");
        }
    }
    Some((image, SectionKept { tris: scene.into_tris(), id, view, pixels, refined, generation: work.generation, again }))
}

/// What a section's or an elevation's picture is drawn from: its scene, the camera and clip it is seen through, its look, and
/// whether the scene was made from the one before.
struct SceneKept {
    scene: Scene,
    cam: Camera,
    clip: view3d::Clip,
    look: Look,
    again: bool,
}

/// The scene of section `id` through `view`, from `kept` where that is of the same view and `work` was brought up to date from
/// its state by one edit ([`section_picture_kept_cancellable`]). `work` is of `m`.
fn section_scene_kept(
    m: &Model,
    work: &SectionWork,
    (id, view, pixels): (Id, View, View),
    fine: Option<crate::component_geometry::SectionFine>,
    kept: Option<SectionKept>,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Option<SceneKept> {
    let (cam, clip) = section_camera(m, id, pixels)?;
    let look = Look::of(m, id);
    let solids = (&work.solids, &work.ranges, &work.placed[..], &work.boxes[..]);
    // Incremental dirty regions describe default geometry. When a fine view may use other geometry,
    // draw the scene again after an edit and keep its unchanged family shapes.
    let (tris, again) = match (kept, &work.edit) {
        // The same state: the same scene.
        (Some(k), _) if k.generation == work.generation => (k.tris, true),
        (Some(k), Some(edit))
            if !k.refined && fine.is_none() && edit.from == k.generation && !edit.made.contains(&id) && cam.eye().is_none() =>
        {
            // What may show where the edit is: what lies before or behind it, looking along the camera, a pixel's room to spare.
            let (back, ..) = cam.axes();
            let room = 2.0 / view.scale.max(1e-9) + 1.0;
            match work.along(&edit.regions, back, room) {
                Some(candidates) => {
                    let again = view3d::SectionAgain { old: k.tris, regions: &edit.regions, made: &edit.made, candidates: &candidates };
                    (Scene::section_tris(m, solids, (&cam, &clip, fine), (&look, false), Some(again), cancelled, None)?, true)
                }
                None => (Scene::section_tris(m, solids, (&cam, &clip, fine), (&look, false), None, cancelled, None)?, false),
            }
        }
        _ => (Scene::section_tris(m, solids, (&cam, &clip, fine), (&look, false), None, cancelled, None)?, false),
    };
    let scene = Scene::section_of(m, tris, cancelled)?.with_symbols(m, (&cam, &clip), &look, scale_of(m, id));
    Some(SceneKept { scene, cam, clip, look, again })
}

/// A section or an elevation as a card draws it, at every framing: its scene through the section's fitted view, turned about
/// that view's target to look along the model's x axis ([`view3d::card_view`]), as the card's mesh; the scene, and each
/// element's faces, which a picture read back from the card picks and selects by. Made once for a state of the model; a pan
/// or a zoom draws it again through [`SectionCard::through`].
pub struct SectionCard {
    pub mesh: std::sync::Arc<view3d::gpu::Mesh>,
    pub scene: std::sync::Arc<Scene>,
    pub faces: std::sync::Arc<view3d::CardFaces>,
    pub look: Look,
    pivot: view3d::P3,
}

impl SectionCard {
    /// The camera and the box the card draws section `id` through at `view`: the same picture as the processor's there.
    pub fn through(&self, m: &Model, id: Id, view: View) -> Option<(Camera, (view3d::P3, view3d::P3))> {
        let (cam, clip) = section_camera(m, id, view)?;
        Some(view3d::card_view(&cam, &clip, self.pivot))
    }
}

/// The side, px, of the view a section's card is made through: its fitted view, which shows all it does.
const CARD_FIT: u32 = 1024;

/// What a card draws section `id`'s pictures from, at every framing ([`SectionCard`]); none when cancelled.
pub fn section_card_cancellable(m: &Model, work: &SectionWork, id: Id, cancelled: &(dyn Fn() -> bool + Sync)) -> Option<SectionCard> {
    // shortcut: no card where a scan's index is open, its points being read for each framing, which the processor's picture does;
    // stream the nodes into the section's card if its pans on the processor are too slow.
    if cancelled() || m.clouds.values().any(|c| c.indexed().is_some()) {
        return None;
    }
    if !work.serves(m, id) {
        let fresh = SectionWork::new_for_view_cancellable(m, id, cancelled)?;
        return section_card_cancellable(m, &fresh, id, cancelled);
    }
    let fit = section_fit_cancellable(m, work, id, CARD_FIT, CARD_FIT, cancelled)?;
    let SceneKept { scene, cam, look, .. } = section_scene_kept(m, work, (id, fit, fit), None, None, cancelled)?;
    // The faces that show a pattern, as they stand before the scene is turned.
    let surfaces = surfaces::of_card(m, &scene, &look, cam.axes().0)?;
    let pivot = cam.target;
    let scene = scene.turned(pivot, -cam.azimuth);
    if cancelled() {
        return None;
    }
    let look = look.in_hidden_line();
    let mut mesh = view3d::gpu::Mesh::new_cancellable(&scene, &look, cancelled).ok()??;
    // A section's picture draws its edges and nothing else of what a 3D view's display adds.
    mesh.display = view3d::DisplayOptions::default();
    let faces = view3d::CardFaces::of(&scene, surfaces);
    Some(SectionCard { mesh: std::sync::Arc::new(mesh), scene: std::sync::Arc::new(scene), faces: std::sync::Arc::new(faces), look, pivot })
}

/// Render on a worker, checking cancellation between geometry/raster chunks.
/// `work` must belong to this exact immutable model snapshot.
pub fn section_picture_cancellable(
    m: &Model,
    work: &SectionWork,
    id: Id,
    view: View,
    tints: &[(Id, Rgb)],
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Option<Image> {
    section_picture_of_cancellable(m, work, id, view, view, tints, cancelled)
}

/// [`section_picture_cancellable`] at the display's pixel density.
pub fn section_picture_of_cancellable(
    m: &Model,
    work: &SectionWork,
    id: Id,
    view: View,
    pixels: View,
    tints: &[(Id, Rgb)],
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Option<Image> {
    if cancelled() {
        return None;
    }
    if !work.serves(m, id) {
        let fresh = SectionWork::new_for_view_cancellable(m, id, cancelled)?;
        return section_picture_of_cancellable(m, &fresh, id, view, pixels, tints, cancelled);
    }
    let fine = section_fine_of(m, id, view);
    let (cam, clip) = section_camera(m, id, pixels)?;
    let look = Look::of(m, id);
    let scene = Scene::section_cancellable(
        m,
        (&work.solids, &work.ranges, &work.placed, &work.boxes),
        (&cam, &clip, fine),
        (&look, scale_of(m, id)),
        cancelled,
        None,
    )?;
    let detail = scan_detail_for(m, &cam, &look);
    let mut image = scene.cut_detailed_cancellable((&cam, &clip), tints, &look, cancelled, &detail);
    if !cancelled() {
        surfaces::attach(m, &scene, &look, &cam, &mut image);
    }
    (!cancelled()).then_some(image)
}

/// The most pixels a picture made in parts has: more than the whole of the largest custom paper, 6,096 px square.
pub const MAX_PARTED: u64 = 5 * (view3d::MAX_SIDE as u64).pow(2) / 2;
/// How far, px, a part of a picture is drawn past its own pixels, so the edges at a seam are drawn as in one picture.
const SEAM: u32 = 8;

/// A part of a view's picture: what it is drawn through, where its own pixels start in it and in the whole, and how many.
struct PicturePart {
    view: View,
    from: (u32, u32),
    at: (u32, u32),
    size: (u32, u32),
}

/// The parts the picture of `view` is drawn in: one, itself, where the largest picture holds it; none past [`MAX_PARTED`].
fn picture_parts(view: View) -> Option<Vec<PicturePart>> {
    let size = (view.width, view.height);
    if size.0.max(size.1) <= view3d::MAX_SIDE {
        return Some(vec![PicturePart { view, from: (0, 0), at: (0, 0), size }]);
    }
    if u64::from(size.0) * u64::from(size.1) > MAX_PARTED {
        return None;
    }
    let step = view3d::MAX_SIDE - 2 * SEAM;
    // Each part's own pixels, and those drawn: a seam's worth more on every side that has a neighbour.
    let spans = |side: u32| {
        (0..side).step_by(step as usize).map(move |from| {
            let to = (from + step).min(side);
            (from, to, from.saturating_sub(SEAM), (to + SEAM).min(side))
        })
    };
    let mut parts = Vec::new();
    for (top, bottom, y0, y1) in spans(size.1) {
        for (left, right, x0, x1) in spans(size.0) {
            let part = View {
                cx: view.cx + (f64::from(x0 + x1) - f64::from(size.0)) / 2.0 / view.scale,
                cy: view.cy - (f64::from(y0 + y1) - f64::from(size.1)) / 2.0 / view.scale,
                width: x1 - x0,
                height: y1 - y0,
                ..view
            };
            parts.push(PicturePart { view: part, from: (left - x0, top - y0), at: (left, top), size: (right - left, bottom - top) });
        }
    }
    Some(parts)
}

/// Render a live section at full pixel density. Each callback draws an untinted
/// tile with a halo for hidden-line detection. Only complete frames are returned.
pub fn tiled_section(pixels: View, mut draw: impl FnMut(View) -> Option<Image>) -> Option<Image> {
    let parts = picture_parts(pixels)?;
    if parts.len() == 1 {
        return draw(pixels);
    }
    let mut whole = Image::blank(pixels.width, pixels.height);
    let mut edges = vec![false; pixels.width as usize * pixels.height as usize];
    for part in parts {
        let tile = draw(part.view)?;
        if (tile.width, tile.height) != (part.view.width, part.view.height) {
            return None;
        }
        whole.put(&tile, part.from, part.at, part.size);
        let src = tile.section_edges()?;
        let n = part.size.0 as usize;
        for row in 0..part.size.1 {
            let a = ((part.from.1 + row) * tile.width + part.from.0) as usize;
            let b = ((part.at.1 + row) * pixels.width + part.at.0) as usize;
            edges[b..b + n].copy_from_slice(&src[a..a + n]);
        }
    }
    whole.set_section_edges(edges);
    Some(whole)
}

/// [`section_picture`], of `w`'s solids and points. A view longer than the largest picture, as an elevation of a long
/// building is on a sheet, is drawn in parts, joined; past [`MAX_PARTED`] it stops at the largest picture's side.
pub(crate) fn section_picture_in(m: &Model, w: &SectionWork, id: impl Key, view: View, tints: &[(Id, Rgb)]) -> Option<Image> {
    let parts = match picture_parts(view) {
        Some(parts) if parts.len() > 1 => parts,
        _ => return section_picture_of_in(m, w, id, view, view, tints),
    };
    let mut whole = Image::blank(view.width, view.height);
    for part in parts {
        let picture = section_picture_of_in(m, w, id, view, part.view, tints)?;
        whole.put(&picture, part.from, part.at, part.size);
    }
    Some(whole)
}

fn section_picture_of_in(m: &Model, w: &SectionWork, id: impl Key, view: View, pixels: View, tints: &[(Id, Rgb)]) -> Option<Image> {
    section_picture_capturing(m, w, id, (view, pixels), tints, None)
}

/// [`section_picture_of_in`], what its scene builds of each component, door and window kept in `capture`.
fn section_picture_capturing(
    m: &Model,
    w: &SectionWork,
    id: impl Key,
    (view, pixels): (View, View),
    tints: &[(Id, Rgb)],
    capture: Option<&ElevationCapture>,
) -> Option<Image> {
    let fine = section_fine_of(m, id, view);
    let (cam, clip) = section_camera(m, id, pixels)?;
    let look = Look::of(m, id);
    let detail = scan_detail_for(m, &cam, &look);
    let work: view3d::Work<'_> = (&w.solids, &w.ranges, &w.placed, &w.boxes);
    let scene = Scene::section_capturing(m, work, (&cam, &clip, fine), (&look, scale_of(m, id)), capture);
    let mut picture = scene.cut_detailed(&cam, &clip, tints, &look, &detail);
    // Its twin, which tests hold it to: the picture of the whole scene.
    #[cfg(test)]
    if twins() {
        let whole = if fine.is_some() { Scene::section_whole(m, work, (&cam, &clip, fine), &look) } else { Scene::of_sections(m) };
        let whole = whole.with_symbols(m, (&cam, &clip), &look, scale_of(m, id));
        if let Err(e) = picture.same_as(&whole.cut_detailed(&cam, &clip, tints, &look, &detail)) {
            panic!("a section's picture from what can show in it isn't the whole scene's: {e}");
        }
    }
    surfaces::attach(m, &scene, &look, &cam, &mut picture);
    Some(picture)
}

/// The pixels past a part's own a trace takes too, so the edge between two parts is found.
const TRACE_SEAM: u32 = 1;

/// The scan background, styled projection, and cut overlay of a section, an elevation or a detail of one placed by `vp`: what a
/// sheet draws of it through `view`, the projected edges and the families' own lines as lines and not a picture. One longer
/// than the largest picture is traced in the parts its picture is drawn in ([`section_picture_in`]).
pub(crate) fn section_trace(m: &Model, w: &SectionWork, vp: &Viewport, view: View) -> Result<Option<(Image, Drawing)>, view3d::TraceError> {
    let Some(id) = m.elements.id(vp.view).filter(|id| section_camera(m, *id, view).is_some()) else { return Ok(None) };
    let (look, scale) = (Look::of(m, id), scale_of(m, id));
    let fine = section_fine_of(m, id, view);
    let mut projection = Drawing::new(view);
    projection.weights = m.line_weights().at(vp.scale);
    let mut whole: Option<Image> = None;
    let parts = picture_parts(view).ok_or(view3d::TraceError)?;
    let alone = parts.len() == 1;
    for part in parts {
        let Some((cam, clip)) = section_camera(m, id, part.view) else { continue };
        let mut scene = Scene::traced_section(m, (&w.solids, &w.ranges, &w.placed, &w.boxes), (&cam, &clip, fine), (&look, scale));
        let strokes = scene.take_strokes();
        let mut image = scene.cut_detailed(&cam, &clip, &[], &look, &scan_detail_for(m, &cam, &look));
        surfaces::attach(m, &scene, &look, &cam, &mut image);
        let (from, at, size) = (part.from, part.at, part.size);
        let window = [from.0, from.0 + size.0 + TRACE_SEAM, from.1, from.1 + size.1 + TRACE_SEAM];
        let place = |(x, y): (f32, f32)| (x - from.0 as f32 + at.0 as f32, y - from.1 as f32 + at.1 as f32);
        for path in scene.trace_cut((&cam, &clip), &mut image, window)? {
            let Some((owner, sub)) = path.key else { continue };
            projection.own(Some(owner));
            projection.sub(sub);
            let pen = projection_pen(m, owner, sub);
            // The window starts at the part's own pixels.
            let pts = path.points.into_iter().map(|P2(x, y)| ((x + f64::from(at.0)) as f32, (y + f64::from(at.1)) as f32)).collect();
            projection.stroke(pts, pen, view3d::EDGE, None, path.closed);
        }
        // The families' model lines and their symbols, where nothing nearer hides them.
        for stroke in &strokes {
            if look.line_edge(stroke.owner, stroke.sub, stroke.color).is_none() {
                continue;
            }
            projection.own(Some(stroke.owner));
            projection.sub(stroke.sub);
            let pen = style_of(m, Some(stroke.owner), stroke.sub).projection;
            for run in Scene::stroke_runs(stroke, (&cam, &clip), &look, &image) {
                projection.stroke(run.into_iter().map(place).collect(), pen, stroke.color, None, false);
            }
        }
        if alone {
            whole = Some(image);
        } else {
            whole.get_or_insert_with(|| Image::blank(view.width, view.height)).put(&image, from, at, size);
        }
    }
    let Some(image) = whole else { return Ok(None) };
    projection.own(None);
    projection.sub(None);
    look.dress(&mut projection);
    projection.weigh(|_| false);
    let mut over = section_base(m, w, id, view, 1.0, vp.scale);
    surfaces::draw(&mut over, m, id, &image);
    if regions::wanted(m, id) {
        over.regions.projected(&image, view, &projection.prims);
    }
    let mut over = section_finish(m, id, over, false, Some(&image), Some(&projection));
    let caps = over.take_caps();
    for (((prim, owner), part), cap) in over.prims.into_iter().zip(over.owners).zip(over.parts).zip(caps) {
        keep(&mut projection, prim, owner, part, None, cap);
    }
    projection.notes = over.notes;
    Ok(Some((image, projection)))
}

/// What section or elevation `id` draws over its picture through `view`: where its line cuts
/// the solids, in poché; its levels, named past its end; the grids it crosses; its notes and spot
/// elevations; and its name. Cropped, only what lies between its crop's heights.
pub fn section(m: &Model, id: impl Key, view: View) -> Drawing {
    section_in(m, &SectionWork::new_for_view(m, id), id, view, annotation(m, id, view), scale_of(m, id), None)
}

/// [`section`], over `picture`, which [`section_image`] drew (at `view`'s size or a multiple of it): what its regions keep of
/// the picture's ink comes from there, instead of from a picture drawn again, which costs as much as the picture does.
pub fn section_over(m: &Model, id: impl Key, view: View, picture: &Image) -> Drawing {
    section_in(m, &SectionWork::new_for_view(m, id), id, view, annotation(m, id, view), scale_of(m, id), Some(picture))
}

/// Section or elevation `id` as `section` draws it but for its name, its annotation `k` times the size it is laid out at: a
/// sheet's, at paper size, whose viewport has a title of its own. Its pens are the line weights' at the scale `k` and `view` make, a viewport's.
pub fn section_at(m: &Model, id: impl Key, view: View, k: f32) -> Drawing {
    section_drawn(m, &SectionWork::new_for_view(m, id), id, view, k, f64::from(k) * sheet::DENSITY / view.scale, None, false)
}

/// [`section_at`], over `picture` as [`section_over`] is.
pub fn section_at_over(m: &Model, id: impl Key, view: View, k: f32, picture: &Image) -> Drawing {
    section_at_over_in(m, &SectionWork::new_for_view(m, id), id, view, k, picture)
}

/// [`section_at_over`], of `w`'s solids and points.
pub(crate) fn section_at_over_in(m: &Model, w: &SectionWork, id: impl Key, view: View, k: f32, picture: &Image) -> Drawing {
    section_drawn(m, w, id, view, k, f64::from(k) * sheet::DENSITY / view.scale, Some(picture), false)
}

/// The model cut and datums for one immutable snapshot and framing. Repainting
/// view annotations/region ink reads this base without constructing or cutting solids.
/// Keep it with the exact model snapshot supplied to `new`.
pub struct SectionOverlay {
    id: Id,
    base: Drawing,
    levels: std::collections::BTreeMap<Id, (f64, f64)>,
    patterns: surfaces::Kept,
}

impl SectionOverlay {
    pub fn new(m: &Model, work: &SectionWork, id: Id, view: View) -> Self {
        if !work.serves(m, id) {
            return Self::new(m, &SectionWork::new_for_view(m, id), id, view);
        }
        Self {
            id,
            base: section_base(m, work, id, view, annotation(m, id, view), scale_of(m, id)),
            levels: section_level_ends(m, work, id, &|| false).unwrap_or_default(),
            patterns: surfaces::Kept::default(),
        }
    }

    /// Cached datum endpoints for lightweight grips; never rebuild geometry on hover/selection.
    pub fn levels(&self) -> &std::collections::BTreeMap<Id, (f64, f64)> {
        &self.levels
    }

    pub fn new_cancellable(m: &Model, work: &SectionWork, id: Id, view: View, cancelled: &(dyn Fn() -> bool + Sync)) -> Option<Self> {
        if !work.serves(m, id) {
            let fresh = SectionWork::new_for_view_cancellable(m, id, cancelled)?;
            return Self::new_cancellable(m, &fresh, id, view, cancelled);
        }
        let base = section_base_cancellable(m, work, id, view, annotation(m, id, view), scale_of(m, id), cancelled)?;
        if cancelled() {
            return None;
        }
        let levels = section_level_ends(m, work, id, cancelled)?;
        (!cancelled()).then_some(Self { id, base, levels, patterns: surfaces::Kept::default() })
    }

    /// The section drawn over `picture`, as [`section_over`] draws it but for its name: a window letters that itself over
    /// its canvas, as it does a plan's, and shows it in the view's tab.
    pub fn draw(&self, m: &Model, picture: Option<&Image>) -> Drawing {
        self.draw_cancellable(m, picture, &|| false).unwrap_or_else(|| Drawing::new(self.base.view))
    }

    pub fn draw_cancellable(&self, m: &Model, picture: Option<&Image>, cancelled: &(dyn Fn() -> bool + Sync)) -> Option<Drawing> {
        if cancelled() {
            return None;
        }
        let b = &self.base;
        let mut d = Drawing {
            view: b.view,
            prims: b.prims.clone(),
            owners: b.owners.clone(),
            parts: b.parts.clone(),
            pens: b.pens.clone(),
            subs: b.subs.clone(),
            caps: b.caps.clone(),
            regions: regions::Layers::new(b.regions.end(), Some(self.id)),
            notes: b.notes.clone(),
            nested: b.nested.clone(),
            frames: b.frames.clone(),
            weights: b.weights,
            owner: None,
            part: b.part,
            sub: None,
            cap: crate::lines::LineCap::Round,
            k: b.k,
            paper: b.paper,
            detail: b.detail,
            pattern_styles: b.pattern_styles.clone(),
            transparencies: b.transparencies.clone(),
            on_top: b.on_top.clone(),
            pictured: b.pictured,
            limited: b.limited,
            heights: b.heights,
            grid: std::sync::OnceLock::new(),
            stages: Vec::new(),
            drawers: Vec::new(),
            stage: 0,
            drawer: None,
        };
        if let Some(image) = picture {
            self.patterns.draw(&mut d, m, self.id, image);
            d.picture(m, self.id, image);
        }
        section_finish_cancellable(m, self.id, d, false, picture, None, cancelled)
    }
}

/// [`section_at`], its pens the line weights' at 1 : `n`.
/// What fills the opening of door or window `by` in wall `w` (`id`) where a level plane at `cut` passes through it: the wall
/// between its jambs, from face to face, or a strip for each layer the view shows as a layer where it hides some, or draws one
/// as its framing.
fn infill(m: &Model, look: &Look, w: &crate::model::Wall, id: Id, by: Id, cut: f64) -> Vec<Vec<P2>> {
    let Some(e @ (Element::Door(o) | Element::Window(o))) = m.elements.get(by) else { return Vec::new() };
    if o.host != m.guid(id) {
        return Vec::new();
    }
    let axis = Axis::of(w);
    let voids = m.opening_voids_in_phase(e, look.phase());
    // As wide as its family's voids are there, or as its type is.
    let (s0, s1) = if voids.is_empty() {
        match walls::hole_in_phase(m, w, e, o, look.phase()) {
            Some(h) if h.bottom <= cut && cut <= h.top => (h.s0, h.s1),
            _ => return Vec::new(),
        }
    } else {
        let across = voids.iter().flat_map(|v| crate::family::views::plan_cut(v, cut)).flatten().map(|q| axis.project(q).0);
        across.fold((f64::MAX, f64::MIN), |(a, b), s| (a.min(s), b.max(s)))
    };
    let (s0, s1) = (s0.max(0.0), s1.min(axis.length()));
    if s0 >= s1 {
        return Vec::new();
    }
    let (ext, int) = walls::faces_at_in_phase(m, w, Some(cut), look.phase());
    let strip = |a: f64, b: f64| axis.points(s0, s1, a).into_iter().chain(axis.points(s1, s0, b)).collect::<Vec<P2>>();
    let layers = m.wall_layers_at(w, look.phase());
    let members = (!look.unframed() && m.wall_framing(w).is_some()).then(|| crate::framing::structure(m, w)).flatten().map(|(k, _)| k);
    let total: f64 = layers.iter().map(|l| l.thickness).sum();
    if total <= 0.0 || (members.is_none() && !hides_layers_of(m, look, id)) {
        return vec![strip(ext, int)];
    }
    let mut above = 0.0;
    let mut out = Vec::new();
    for (k, l) in layers.iter().enumerate() {
        let (from, to) = (above / total, (above + l.thickness) / total);
        above += l.thickness;
        if to > from && members != Some(k) && !look.hides_layer(l.function) {
            out.push(strip(ext + (int - ext) * from, ext + (int - ext) * to));
        }
    }
    out
}

/// Whether `look` hides some of the layers of element `id`, a wall: then it is drawn as the others.
fn hides_layers_of(m: &Model, look: &Look, id: Id) -> bool {
    look.hides_layers() && m.wall(id).is_some_and(|w| m.wall_layers_at(w, look.phase()).iter().any(|l| look.hides_layer(l.function)))
}

/// The lines between a wall's layers `look` draws: those between two layers it shows, and a butt's seam where it shows them all.
fn shown_interfaces<'a>(geometry: &'a walls::LayerGeometry, layers: &'a [Layer], look: &'a Look) -> impl Iterator<Item = &'a [P2]> + 'a {
    let shown = move |k: usize| layers.get(k).is_none_or(|l| !look.hides_layer(l.function));
    let all = (0..layers.len()).all(shown);
    geometry
        .interfaces()
        .enumerate()
        .filter(move |(i, _)| if *i + 1 < layers.len() { shown(*i) && shown(i + 1) } else { all })
        .map(|(_, l)| l)
}

fn section_in(m: &Model, work: &SectionWork, id: impl Key, view: View, k: f32, n: f64, picture: Option<&Image>) -> Drawing {
    section_drawn(m, work, id, view, k, n, picture, true)
}

/// [`section_in`], its name lettered on it where it is `titled`.
#[allow(clippy::too_many_arguments)]
fn section_drawn(
    m: &Model,
    work: &SectionWork,
    id: impl Key,
    view: View,
    k: f32,
    n: f64,
    picture: Option<&Image>,
    titled: bool,
) -> Drawing {
    let mut d = section_base(m, work, id, view, k, n);
    let Some(id) = m.elements.id(id) else { return d };
    if let Some(image) = picture {
        surfaces::draw(&mut d, m, id, image);
        d.picture(m, id, image);
    }
    let projected;
    let picture = if picture.is_none() && !revision_clouds::targets(m, m.guid(id)).is_empty() {
        projected = section_picture_in(m, work, id, view, &[]);
        projected.as_ref()
    } else {
        picture
    };
    section_finish(m, id, d, titled, picture, None)
}

fn section_base(m: &Model, work: &SectionWork, id: impl Key, view: View, k: f32, n: f64) -> Drawing {
    section_base_cancellable(m, work, id, view, k, n, &|| false).unwrap_or_else(|| Drawing::new(view))
}

fn section_base_cancellable(
    m: &Model,
    work: &SectionWork,
    id: impl Key,
    view: View,
    k: f32,
    n: f64,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Option<Drawing> {
    if cancelled() {
        return None;
    }
    let mut d = Drawing::new(view);
    (d.k, d.paper, d.detail, d.weights) = (k, paper_of(n, view.scale), detail_of(m, id), m.line_weights().at(n));
    let Some(v) = m.section_geometry(id) else { return Some(d) };
    let look = Look::of(m, id);
    d.pattern_styles = look.pattern_styles();
    // With a near clip the plane on the line is cut away too: nothing is cut at it, in poché or otherwise (the price of
    // seeing a band past it, ТЗ-029.1).
    let cut_at_line = v.near.unwrap_or(0.0) <= TOL;
    let u = (v.end - v.start).unit();
    let (first, last) = span(m, work, &v, &look, cancelled)?;
    // Each element's cut pieces, filled as one so where they meet (a roof's slopes at its ridge)
    // leaves no seam.
    let mut cuts: std::collections::BTreeMap<Id, Vec<Vec<P2>>> = std::collections::BTreeMap::new();
    // A framed floor's or roof's members where the line cuts them: filled with the rest, patterned in their own material.
    let mut joists: std::collections::BTreeMap<Id, Vec<Vec<P2>>> = std::collections::BTreeMap::new();
    // What a roof's fascias cut (a roof's meshes are its fascias): drawn in their own poché, never banded by the roof's layers.
    let mut trims: std::collections::BTreeMap<Id, Vec<Vec<P2>>> = std::collections::BTreeMap::new();
    #[cfg(test)]
    let solids: Vec<&view3d::Solid> = work.shown(&look).collect();
    d.part(Part::Cut);
    // A bar lies inside the concrete it reinforces, so its cuts are dots over that poché, not pieces of it.
    let mut dots: Vec<(Id, Vec<P2>)> = Vec::new();
    // Each framing member cut, outlined on its own: members of one material never run together into one piece.
    let mut members: Vec<(Id, Vec<P2>)> = Vec::new();
    // A mass is outlined where the line cuts it, below, not filled.
    // What lies all on one side of the line's upright plane is cut by none of it, whatever it is made of.
    let side = |q: P2| (q - v.start).dot(u.perp());
    #[cfg(test)]
    let one_side = |id: Id| {
        work.box_of(id).is_some_and(|[lo, hi]| {
            let s = [P2(lo[0], lo[1]), P2(hi[0], lo[1]), P2(hi[0], hi[1]), P2(lo[0], hi[1])].map(side);
            s.iter().all(|x| *x > 1e-3) || s.iter().all(|x| *x < -1e-3)
        })
    };
    // Its twin, which tests hold it to: what is left out cuts nothing.
    #[cfg(test)]
    for s in solids.iter().filter(|s| one_side(s.owner())) {
        if cancelled() {
            return None;
        }
        assert!(
            s.section_cuts(v.start + u * first, u, last - first).is_empty(),
            "{} is cut by a line it lies all on one side of",
            s.owner()
        );
    }
    // The solids of what the line's plane may cross, element by element, as they are in the work: the box asked first, then
    // what it is.
    let all_one_side = |lo: &[f64; 3], hi: &[f64; 3]| {
        let s = [P2(lo[0], lo[1]), P2(hi[0], lo[1]), P2(hi[0], hi[1]), P2(lo[0], hi[1])].map(side);
        s.iter().all(|x| *x > 1e-3) || s.iter().all(|x| *x < -1e-3)
    };
    let crossed = |at: usize| work.boxes.get(at).copied().flatten().is_none_or(|[lo, hi]| !all_one_side(&lo, &hi));
    let mut near: Vec<&view3d::Solid> = Vec::new();
    for (at, (id, _)) in work.placed.iter().enumerate() {
        if !crossed(at) {
            continue;
        }
        near.extend(work.ranges.get(id).into_iter().flat_map(|r| work.solids.in_range(r.clone())).filter(|s| s.seen_in(&look)));
    }
    // A wall with layers of a function the view hides (Walls > Finish) is cut as its other layers: its solids split into theirs.
    let split: Vec<view3d::Solid> = near
        .iter()
        .filter(|s| hides_layers_of(m, &look, s.owner()))
        .flat_map(|s| view3d::layered_with_at(m, (*s).clone(), look.phase()))
        .map(|(s, _)| s)
        .collect();
    let near: Vec<&view3d::Solid> = near.into_iter().filter(|s| !hides_layers_of(m, &look, s.owner())).chain(split.iter()).collect();
    // What materials' priorities have a say over is drawn from what is left of its layers, not from its type's ([`joins::Bands`]).
    let mut bands = joins::Bands::of(m, &near, look.phase());
    // The cut pieces of forms drawn in a subcategory, each its owner's, its place among the owner's cuts and that subcategory.
    let mut subbed: Vec<(Id, usize, &'static str)> = Vec::new();
    // A family's form whose Visibility Settings keep it out of this view's cut isn't cut (F8).
    // Each element's pieces, for what the line cuts of them where two meet.
    let mut solids_of: std::collections::BTreeMap<Id, Vec<&view3d::Solid>> = std::collections::BTreeMap::new();
    for s in near
        .iter()
        .filter(|s| cut_at_line && !matches!(m.elements.get(s.owner()), Some(Element::Mass(_))) && look.forms_show(s.vis(), true))
    {
        if cancelled() {
            return None;
        }
        let bar = matches!(m.elements.get(s.owner()), Some(Element::Rebar(_)));
        let member = crate::family::visibility::framing(s.vis()) == Some(true);
        let joist = member && matches!(m.elements.get(s.owner()), Some(Element::Floor(_) | Element::Roof(_)));
        if bands.has(s.owner()) {
            bands.add(m, s, look.phase(), |piece| {
                let rings = piece.section_cuts(v.start + u * first, u, last - first);
                rings.into_iter().map(|r| r.into_iter().map(|q| P2(q.0 + first, q.1)).collect()).collect()
            });
        }
        // Cut from where the view begins, then back along the line from its start.
        for ring in s.section_cuts(v.start + u * first, u, last - first) {
            let ring: Vec<P2> = ring.into_iter().map(|q| P2(q.0 + first, q.1)).collect();
            if joist {
                joists.entry(s.owner()).or_default().push(ring.clone());
            }
            if matches!(s, view3d::Solid::Mesh { .. }) && matches!(m.elements.get(s.owner()), Some(Element::Roof(_))) {
                trims.entry(s.owner()).or_default().push(ring.clone());
            }
            if member {
                members.push((s.owner(), ring.clone()));
            }
            if bar {
                dots.push((s.owner(), ring));
            } else {
                // A family door's or window's form drawn in a subcategory, outlined in it.
                let all = cuts.entry(s.owner()).or_default();
                if let Some(sub) = crate::subcategory::of_tag(s.part()).filter(|_| !member) {
                    subbed.push((s.owner(), all.len(), sub));
                }
                all.push(ring);
            }
        }
        if !bar && !member {
            solids_of.entry(s.owner()).or_default().push(s);
        }
    }
    // A line right along where two of an element's pieces meet crosses neither: a gable roof cut on its ridge.
    for (id, solids) in &solids_of {
        for ring in view3d::seam_cuts(solids, v.start + u * first, u, last - first) {
            cuts.entry(*id).or_default().push(ring.into_iter().map(|q| P2(q.0 + first, q.1)).collect());
        }
    }
    // The round runs not made yet, and the components a section cuts (the work holds none of theirs): only those whose
    // boxes the line's plane crosses.
    let fine = section_fine_of(m, id, view);
    let mut lazy = crate::component_geometry::Components::for_section(m, fine);
    let cut_component = |e: &Element| match e {
        Element::Component(c) => m.families.get(&c.family).is_some_and(crate::family::Family::cuts_in_views),
        _ => false,
    };
    for (at, (id, _)) in work.placed.iter().enumerate() {
        if !twins()
            && view3d::section_component_bounds(m, *id, work.boxes.get(at).copied().flatten(), fine)
                .is_some_and(|[lo, hi]| all_one_side(&lo, &hi))
        {
            continue;
        }
        if !look.shows(*id) {
            continue;
        }
        let Some(e) = m.elements.get(*id).filter(|e| (e.run().is_some() && work.cell(at).is_some()) || cut_component(e)) else {
            continue;
        };
        if !cut_at_line {
            continue;
        }
        if cancelled() {
            return None;
        }
        // A form drawn in a subcategory the view hides isn't cut; one it draws is outlined in that subcategory.
        for s in view3d::lazy_solids(m, *id, e, &mut lazy).into_iter().filter(|s| look.forms_show(s.vis(), true) && s.seen_in(&look)) {
            let rings = s.cuts(v.start + u * first, u, last - first);
            // Its twin, which tests hold it to: what is left out cuts nothing.
            #[cfg(test)]
            assert!(!twins() || fine.is_some() || !one_side(*id) || rings.is_empty(), "{id} is cut by a line it lies all on one side of");
            let sub = crate::subcategory::of_tag(s.part());
            for ring in rings {
                let all = cuts.entry(*id).or_default();
                if let Some(sub) = sub {
                    subbed.push((*id, all.len(), sub));
                }
                all.push(ring.into_iter().map(|q| P2(q.0 + first, q.1)).collect());
            }
        }
    }
    // The ground: a toposolid's mesh is not cut, so each of its slabs the line crosses gives its piece, between its
    // bottom's line and its top's there. Exact: a slab stands between two planes.
    for (at, (id, _)) in work.placed.iter().enumerate() {
        let Some(Element::Toposolid(t)) = m.elements.get(*id) else { continue };
        if !cut_at_line || !crossed(at) || !look.shows(*id) {
            continue;
        }
        if cancelled() {
            return None;
        }
        // Read a hair to one side of the line: a line drawn along a fold of the top lies on the edge of the slabs either
        // side of it, and on an edge nothing is in or out.
        let beside = v.start + u.perp() * 0.013;
        for slab in m.toposolid_slabs(t) {
            for (s0, s1) in view3d::crossings(&slab.ring, beside, u) {
                let (a, b) = (s0.max(first), s1.min(last));
                if b - a <= 1e-6 {
                    continue;
                }
                let plan = |s: f64| beside + u * s;
                let mut piece = vec![P2(a, slab.bottom.at(plan(a))), P2(b, slab.bottom.at(plan(b)))];
                // Where its top comes down to its bottom at an end, that end is one corner, not two.
                for (s, low) in [(b, slab.bottom.at(plan(b))), (a, slab.bottom.at(plan(a)))] {
                    let high = slab.top.at(plan(s));
                    if high - low > 1e-6 {
                        piece.push(P2(s, high));
                    }
                }
                if piece.len() >= 3 {
                    cuts.entry(*id).or_default().push(piece);
                }
            }
        }
    }
    // A toposurface has no thickness: where the line crosses it, its profile is a line, inked as what is cut is.
    let mut profiles: Vec<(Id, Vec<Vec<P2>>)> = Vec::new();
    for (at, (id, _)) in work.placed.iter().enumerate() {
        let Some(Element::Toposurface(t)) = m.elements.get(*id) else { continue };
        if !cut_at_line || !crossed(at) || !look.shows(*id) {
            continue;
        }
        if cancelled() {
            return None;
        }
        let beside = v.start + u.perp() * 0.013;
        let mut spans: Vec<[P2; 2]> = Vec::new();
        for (ring, plane) in &m.toposurface_kept(t).pieces {
            for (s0, s1) in view3d::crossings(ring, beside, u) {
                let (a, b) = (s0.max(first), s1.min(last));
                if b - a > 1e-6 {
                    spans.push([P2(a, plane.at(beside + u * a)), P2(b, plane.at(beside + u * b))]);
                }
            }
        }
        // End to end along the line, each run of them one line.
        spans.sort_by(|p, q| p[0].0.total_cmp(&q[0].0));
        let mut runs: Vec<Vec<P2>> = Vec::new();
        for [a, b] in spans {
            match runs.last_mut() {
                Some(run) if run.last().is_some_and(|e| e.dist(a) < 0.5) => run.push(b),
                _ => runs.push(vec![a, b]),
            }
        }
        profiles.push((*id, runs));
    }
    // Poché, then the edge of what is cut over it: joined walls show their union, as in plan, filled
    // as one first so no seam shows where pieces meet.
    d.owner = None;
    let mut unions: Vec<(Rgb, Vec<Vec<P2>>)> = Vec::new();
    for (owner, rings) in &cuts {
        if cancelled() {
            return None;
        }
        let color = look.cut_fill(*owner, POCHE);
        match unions.iter_mut().find(|(c, _)| *c == color) {
            Some((_, all)) => all.extend(rings.iter().cloned()),
            None => unions.push((color, rings.clone())),
        }
    }
    for (color, rings) in unions {
        if cancelled() {
            return None;
        }
        d.fill(&rings, color);
    }
    // In order of the cut's top, as the layer bands below: where two floors lie coincident in
    // the cut, the higher top shows and is picked, not the later id.
    let mut poche: Vec<(&Id, &Vec<Vec<P2>>)> = cuts.iter().collect();
    poche.sort_by(|a, b| {
        let span = |rings: &Vec<Vec<P2>>| {
            rings.iter().flatten().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), q| (lo.min(q.1), hi.max(q.1)))
        };
        let (a_lo, a_hi) = span(a.1);
        let (b_lo, b_hi) = span(b.1);
        // Same top: the deeper cut last, so a finish laid within the plain floor's depth
        // (top held, layer added below it) still shows its interface over the plain band.
        a_hi.total_cmp(&b_hi).then(b_lo.total_cmp(&a_lo)).then(a.0.cmp(b.0))
    });
    for (owner, rings) in poche {
        if cancelled() {
            return None;
        }
        d.owner = Some(*owner);
        if pattern_style(&d, true).is_some() {
            d.fill(rings, PAPER);
            override_patterns(&mut d, m, rings, true, (P2(0.0, 0.0), 0.0));
        } else {
            d.fill(rings, POCHE);
        }
    }
    let in_sub = |owner: Id, at: usize| subbed.iter().any(|(o, k, _)| *o == owner && *k == at);
    let pieces: Vec<(Id, Vec<P2>)> = cuts
        .iter()
        .flat_map(|(owner, rings)| rings.iter().enumerate().filter(|(at, _)| !in_sub(*owner, *at)).map(|(_, r)| (*owner, r.clone())))
        .collect();
    for (owner, runs) in cut_edges(&pieces, 1.0 / d.view.scale, &|_| true) {
        if cancelled() {
            return None;
        }
        d.owner = Some(owner);
        for run in runs {
            ink_cut(&mut d, &run);
        }
    }
    // A form's cut drawn in a subcategory: outlined on its own, in that subcategory's style.
    for (owner, at, sub) in &subbed {
        let Some(ring) = cuts.get(owner).and_then(|rings| rings.get(*at)) else { continue };
        d.owner = Some(*owner);
        d.sub(Some(sub));
        d.line(ring, BY_CATEGORY, INK, true);
        d.sub(None);
    }
    for (owner, ring) in dots {
        if cancelled() {
            return None;
        }
        d.owner = Some(owner);
        d.fill(std::slice::from_ref(&ring), INK);
        ink_cut(&mut d, &ring);
    }
    for (owner, runs) in profiles {
        d.owner = Some(owner);
        for run in runs {
            d.line(&run, BY_CATEGORY, INK, false);
        }
    }
    // A compound wall's layers where the line cuts it: each its material's cut pattern, between where
    // the line crosses its boundaries; a thin line up each boundary between two, as high as the wall
    // stands there, around its openings.
    let lookup = m.lookup();
    let mut pairs = if d.detail == Detail::Coarse { Vec::new() } else { joins::pairs(m, &cuts) };
    if d.detail != Detail::Coarse {
        pairs.extend(bands.pairs(&pairs));
    }
    let mut joined = joins::Layers::of(&pairs);
    for (wall, w) in section_walls(m, &lookup, &v, first, last) {
        if cancelled() {
            return None;
        }
        if !cut_at_line {
            continue;
        }
        let layers = m.wall_layers_at(w, look.phase());
        let statuses = m.wall_layer_statuses_at(w, look.phase());
        if layers.is_empty() || !look.shows(wall) || d.detail == Detail::Coarse || bands.has(wall) {
            continue;
        }
        d.owner = Some(wall);
        // A slanted wall's layers lean across the section with it.
        if w.slant != 0.0 && w.slant.is_finite() {
            let cut = cuts.get(&wall).map_or(&[][..], Vec::as_slice);
            leaning_layers(&mut d, m, (wall, w), &layers, (v.start, u), cut, &look);
            continue;
        }
        let geometry = walls::layer_geometry_in_phase(m, wall, None, look.phase());
        let intervals = if geometry.joined() {
            // At a butt the core and its neighbouring finish can end at different stations.
            // A section can also run lengthwise into the return and cross only its cap.
            (0..layers.len()).map(|k| view3d::crossings(&geometry.band(k), v.start, u)).collect::<Vec<_>>()
        } else {
            let crossings: Vec<Vec<f64>> = geometry
                .lines
                .iter()
                .map(|line| {
                    let mut xs: Vec<f64> = line
                        .windows(2)
                        .filter_map(|seg| {
                            let &[p, q] = seg else { return None };
                            let x = geom::line_intersection(v.start, v.end, p, q).filter(|x| geom::dist_to_segment(*x, p, q) < 1e-6)?;
                            Some((x - v.start).dot(u))
                        })
                        .collect();
                    xs.sort_by(f64::total_cmp);
                    xs.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
                    xs
                })
                .collect();
            crossings
                .windows(2)
                .map(|pair| {
                    let (a, b) = (&pair[0], &pair[1]);
                    if a.len() == b.len() { a.iter().copied().zip(b.iter().copied()).collect() } else { Vec::new() }
                })
                .collect()
        };
        // A framed wall's members are cut in the framing type's material, where it names one.
        let framed = m.wall_framing(w).filter(|_| !look.unframed()).and_then(|_| crate::framing::structure(m, w)).map(|(k, _)| k);
        let timber = framed.and(crate::framing::material(m, w));
        for (k, (layer, spans)) in layers.iter().zip(intervals).enumerate() {
            if look.hides_layer(layer.function) {
                continue;
            }
            let own;
            let layer = match timber.filter(|_| framed == Some(k)) {
                Some(material) => {
                    own = Layer { material: material.to_string(), ..layer.clone() };
                    &own
                }
                None => layer,
            };
            for (s0, s1) in spans {
                let (s0, s1) = (s0.min(s1).max(first), s0.max(s1).min(last));
                for r in cuts.get(&wall).into_iter().flatten() {
                    let part = geom::clip(&geom::clip(r, |q| q.0 - s0), |q| s1 - q.0);
                    if part.len() >= 3 {
                        let room = (s1 - s0) * d.view.scale;
                        cut_layer(&mut d, m, layer, &part, P2(1.0, 0.0), room);
                        match statuses.get(k) {
                            Some(crate::model::LayerStatus::Demolished) => demolished_band(&mut d, &look, &part),
                            Some(crate::model::LayerStatus::New) => new_band(&mut d, &look, &part),
                            _ => {}
                        }
                        joined.add(wall, &layer.material, &part);
                    }
                }
            }
        }
        for line in shown_interfaces(&geometry, &layers, &look) {
            for seg in line.windows(2) {
                let &[p, q] = seg else { continue };
                let Some(x) = geom::line_intersection(v.start, v.end, p, q).filter(|x| geom::dist_to_segment(*x, p, q) < 1e-6) else {
                    continue;
                };
                let along = (x - v.start).dot(u);
                if !(first..=last).contains(&along) {
                    continue;
                }
                // A butt interface can lie on the body edge; test either side of that edge.
                let n = (q - p).unit().perp() * 1e-6;
                let own: Vec<&view3d::Solid> = work
                    .solids
                    .in_range(work.ranges.get(&wall).cloned().unwrap_or(0..0))
                    .filter(|s| s.owner() == wall && (s.over(x) || geometry.joined() && (s.over(x + n) || s.over(x - n))))
                    .collect();
                // Where a door's or a window's voids cut the wall there, up the wall's cut alone, round their shape.
                let spans: Vec<(f64, f64)> = if own.iter().any(|s| matches!(s, view3d::Solid::Mesh { .. })) {
                    let rings = cuts.get(&wall).into_iter().flatten();
                    rings.flat_map(|r| view3d::crossings(r, P2(along, 0.0), P2(0.0, 1.0))).collect()
                } else {
                    own.iter().map(|s| s.z_at(x)).collect()
                };
                for (z0, z1) in spans {
                    d.part(Part::Pattern);
                    d.line(&[P2(along, z0), P2(along, z1)], Pen::PROJECTION, INK, false);
                    d.part(Part::Cut);
                }
            }
        }
    }
    // A wall sweep's profile's symbolic lines, where the line cuts the sweep square to its run (Revit's lines a profile
    // draws but never builds: a cornice's blocking): over its cut, in its line style, or the projection pen without one.
    if cut_at_line {
        for (wall, _) in section_walls(m, &lookup, &v, first, last) {
            if !look.shows(wall) {
                continue;
            }
            let lines = walls::sweeps::symbolic(m, wall, v.start, u, None);
            if lines.is_empty() {
                continue;
            }
            d.owner = Some(wall);
            for l in lines {
                match l.style.as_ref().and_then(|name| m.line_styles.get(name)) {
                    Some(style) => {
                        let style = crate::lines::LineStyle { color: l.color.unwrap_or(style.color), ..style.clone() };
                        let pts = l.pts.iter().map(|p| d.view.px(*p)).collect();
                        d.styled(m, &style, pts, false);
                    }
                    None => d.line(&l.pts, Pen::PROJECTION, l.color.map_or(INK, |[r, g, b]| Rgb(r, g, b)), false),
                }
            }
        }
        d.owner = None;
    }
    // Each layer of a compound floor, roof or ceiling it cuts: its material's cut pattern, a thin
    // line between each two, parallel to its faces. In order of the cut's top, lowest first: where
    // two floors lie coincident in the cut — an existing floor whose composition gains a finish in
    // this phase under a plain floor made in it, say — the higher top is the surface that shows,
    // so its bands draw last and a pick there takes it, instead of whichever element's id is later
    // covering the finish's interface and being selected in its place.
    let coarse = d.detail == Detail::Coarse;
    let mut banded: Vec<(&Id, &Vec<Vec<P2>>)> = cuts.iter().filter(|_| !coarse).collect();
    banded.sort_by(|a, b| {
        let span = |rings: &Vec<Vec<P2>>| {
            rings.iter().flatten().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), q| (lo.min(q.1), hi.max(q.1)))
        };
        let (a_lo, a_hi) = span(a.1);
        let (b_lo, b_hi) = span(b.1);
        // Same top: the deeper cut last, so a finish laid within the plain floor's depth
        // (top held, layer added below it) still shows its interface over the plain band.
        a_hi.total_cmp(&b_hi).then(b_lo.total_cmp(&a_lo)).then(a.0.cmp(b.0))
    });
    for (&owner, rings) in banded {
        if cancelled() {
            return None;
        }
        if bands.has(owner) {
            bands.draw(&mut d, m, owner, &mut joined, &look);
            continue;
        }
        // A framed floor's: its members in their material, and its other pieces' layers where they lie.
        if let Some(Element::Floor(f)) = m.elements.get(owner)
            && m.floor_framing_at(f, look.phase()).is_some()
            && let Some((k, _)) = crate::framing::floor::framed_at(m, f, look.phase())
        {
            let layers = m.floor_layers_at(f, look.phase());
            let z = crate::framing::floor::heights_at(m, f, look.phase());
            let members = joists.get(&owner).map_or(&[][..], Vec::as_slice);
            d.owner = Some(owner);
            for r in rings {
                // A real floor's cut ring is seldom a quad — walls and foundations joining it
                // step its outline — and giving up on it left a framed floor with no layer
                // bands at all in section: a new finish in the view's phase never showed.
                // Such a ring is banded by height, each layer clipped between its levels.
                let quad_ring = quad(r);
                let (x_lo, x_hi) = r.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), q| (lo.min(q.0), hi.max(q.0)));
                let [a0, b0] = quad_ring.map_or([P2(x_lo, 0.0), P2(x_hi, 0.0)], |[a0, b0, _, _]| [a0, b0]);
                let joist = members.contains(r);
                let (lo, hi) = r.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), q| (lo.min(q.1), hi.max(q.1)));
                // A thin line along a member's top where layers lie over it, as between two layers.
                if joist && z.first().is_some_and(|top| hi < top - 1e-6) {
                    d.part(Part::Pattern);
                    d.line(&[P2(a0.0, hi), P2(b0.0, hi)], Pen::PROJECTION, INK, false);
                    d.part(Part::Cut);
                }
                for (j, layer) in layers.iter().enumerate() {
                    let (Some(&top), Some(&bottom)) = (z.get(j), z.get(j + 1)) else { continue };
                    let (z0, z1) = (bottom.max(lo), top.min(hi));
                    if (joist && j != k) || z1 - z0 <= 1e-6 {
                        continue;
                    }
                    let own;
                    let layer = match crate::framing::floor::material_at(m, f, look.phase()).filter(|_| joist) {
                        Some(material) => {
                            own = Layer { material: material.to_string(), ..layer.clone() };
                            &own
                        }
                        None => layer,
                    };
                    let (x0, x1) = (a0.0, b0.0);
                    let room = (z1 - z0).min(x1 - x0) * d.view.scale;
                    if quad_ring.is_some() {
                        cut_layer(&mut d, m, layer, &[P2(x0, z0), P2(x1, z0), P2(x1, z1), P2(x0, z1)], P2(1.0, 0.0), room);
                        joined.add(owner, &layer.material, &[P2(x0, z0), P2(x1, z0), P2(x1, z1), P2(x0, z1)]);
                    } else {
                        let part = geom::clip(&geom::clip(r, |q| q.1 - z0), |q| z1 - q.1);
                        if part.len() >= 3 {
                            cut_layer(&mut d, m, layer, &part, P2(1.0, 0.0), room);
                            joined.add(owner, &layer.material, &part);
                        }
                    }
                    // A thin line over each layer under the piece's top.
                    if !joist && z1 < hi - 1e-6 {
                        d.part(Part::Pattern);
                        if quad_ring.is_some() {
                            d.line(&[P2(x0, z1), P2(x1, z1)], Pen::PROJECTION, INK, false);
                        } else {
                            for (cx0, cx1) in view3d::crossings(r, P2(0.0, z1), P2(1.0, 0.0)) {
                                if cx1 - cx0 > 1e-6 {
                                    d.line(&[P2(cx0, z1), P2(cx1, z1)], Pen::PROJECTION, INK, false);
                                }
                            }
                        }
                        d.part(Part::Cut);
                    }
                }
            }
            continue;
        }
        // A framed roof's, or one a two cut ends at its eaves: its members in their material, and its other pieces' layers
        // between the planes they lie between over the slope each piece is of, wherever the piece's own underside leaves them.
        let roof = match m.elements.get(owner) {
            Some(Element::Roof(r)) => Some(r),
            _ => None,
        };
        let framed = roof.and_then(|r| crate::framing::roof::framed(m, r).filter(|_| m.roof_framing(r).is_some())).map(|(k, _)| k);
        if let Some(r) = roof.filter(|r| framed.is_some() || !r.rafter_cut.is_plumb()) {
            let layers = m.type_layers("roof", &r.type_name);
            let shares = crate::framing::roof::shares(m, r);
            let members = joists.get(&owner).map_or(&[][..], Vec::as_slice);
            let pieces = m.roof_layer_prisms(r);
            let plan = |along: f64| v.start + u * along;
            d.owner = Some(owner);
            for ring in rings {
                let member = framed.is_some() && members.contains(ring);
                let (lo, hi) = ring.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), q| (lo.min(q.0), hi.max(q.0)));
                if hi - lo <= 1e-6 {
                    continue;
                }
                let c = geom::centroid(ring);
                // The slab piece it is cut from: over its middle, its height between that one's underside and top.
                let Some((_, under, top)) = pieces.iter().find(|(p, under, top)| {
                    let q = plan(c.0);
                    geom::contains(p, q) && c.1 >= under.at(q) - 1e-3 && c.1 <= top.at(q) + 1e-3
                }) else {
                    continue;
                };
                let rise = top.at(plan(c.0)) - under.at(plan(c.0));
                let dir = P2(1.0, under.g.dot(u)).unit();
                for (j, layer) in layers.iter().enumerate() {
                    if member && Some(j) != framed {
                        continue;
                    }
                    let (Some(&t), Some(&b)) = (shares.get(j), shares.get(j + 1)) else { continue };
                    let part = if member {
                        ring.clone()
                    } else {
                        let low = geom::clip(ring, |q| q.1 - (under.at(plan(q.0)) + rise * b));
                        geom::clip(&low, |q| under.at(plan(q.0)) + rise * t - q.1)
                    };
                    if part.len() < 3 || geom::area(&part).abs() < 1e-6 {
                        continue;
                    }
                    let own;
                    let layer = match crate::framing::roof::material(m, r).filter(|_| member) {
                        Some(material) => {
                            own = Layer { material: material.to_string(), ..layer.clone() };
                            &own
                        }
                        None => layer,
                    };
                    let room = (rise * (t - b) * dir.0).min(hi - lo) * d.view.scale;
                    cut_layer(&mut d, m, layer, &part, dir, room);
                    // A thin line along the top of each piece under the roof's top, as between two layers.
                    let line_top = if member {
                        let (a0, a1) = (lo, hi);
                        let z = |a: f64| part.iter().filter(|q| (q.0 - a).abs() < 1e-6).map(|q| q.1).fold(f64::NEG_INFINITY, f64::max);
                        (j > 0).then(|| [P2(a0, z(a0)), P2(a1, z(a1))])
                    } else {
                        let edge = part.iter().filter(|q| (q.1 - (under.at(plan(q.0)) + rise * t)).abs() < 1e-6).map(|q| q.0);
                        let (a0, a1) = edge.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), a| (lo.min(a), hi.max(a)));
                        let at = |a: f64| P2(a, under.at(plan(a)) + rise * t);
                        (j > 0 && a1 - a0 > 1e-6).then(|| [at(a0), at(a1)])
                    };
                    if let Some(line) = line_top.filter(|l| l.iter().all(|q| q.1.is_finite())) {
                        d.part(Part::Pattern);
                        d.line(&line, Pen::PROJECTION, INK, false);
                        d.part(Part::Cut);
                    }
                }
            }
            continue;
        }
        // A toposolid's: its layers down from its top as the ground lies, whatever cut the piece out of it.
        if let Some(Element::Toposolid(t)) = m.elements.get(owner) {
            d.owner = Some(owner);
            ground_layers(&mut d, m, t, rings, v.start + u.perp() * 0.013, u);
            continue;
        }
        if let Some(Element::Stair(st)) = m.elements.get(owner) {
            d.owner = Some(owner);
            stair_pieces(&mut d, m, st, &look, (v.start + u * first, u, last - first), first);
            continue;
        }
        // A clad member's finish bands, where priorities don't already draw them: each skin
        // solid cut by the line, in its material, a demolished layer washed in the override.
        if let Some(e) = m.elements.get(owner).filter(|e| matches!(e, Element::Column(_) | Element::StructuralColumn(_) | Element::Beam(_)))
        {
            let layers = m.member_layers_flat(e, look.phase());
            if !layers.is_empty() {
                d.owner = Some(owner);
                for s in solids_of.get(&owner).map_or(&[][..], Vec::as_slice) {
                    let Some(Some(k)) = s.skin() else { continue };
                    let Some(layer) = layers.get(k) else { continue };
                    if look.hides_layer(layer.function) {
                        continue;
                    }
                    for ring in s.section_cuts(v.start + u * first, u, last - first) {
                        let ring: Vec<P2> = ring.into_iter().map(|q| P2(q.0 + first, q.1)).collect();
                        if ring.len() < 3 {
                            continue;
                        }
                        let room = layer.thickness * d.view.scale;
                        cut_layer(&mut d, m, layer, &ring, P2(1.0, 0.0), room);
                        joined.add(owner, &layer.material, &ring);
                        d.part(Part::Pattern);
                        if layer.demolished
                            && let Some(style) = look.demolished().map(|o| &o.cut).filter(|s| !s.is_empty())
                        {
                            let color = style.color.map_or(INK, |[r, g, b]| Rgb(r, g, b));
                            let wash = Rgb(
                                ((u16::from(color.0) + 3 * u16::from(PAPER.0)) / 4) as u8,
                                ((u16::from(color.1) + 3 * u16::from(PAPER.1)) / 4) as u8,
                                ((u16::from(color.2) + 3 * u16::from(PAPER.2)) / 4) as u8,
                            );
                            d.fill(std::slice::from_ref(&ring), wash);
                            d.line(&ring, style.weight.unwrap_or(Pen::CUT), color, true);
                        } else {
                            d.line(&ring, Pen::PROJECTION, INK, true);
                        }
                        d.part(Part::Cut);
                    }
                }
            }
            continue;
        }
        let layers = match m.elements.get(owner) {
            Some(Element::Floor(f)) => m.floor_layers_at(f, look.phase()),
            Some(Element::Roof(r)) => Cow::Borrowed(m.type_layers("roof", &r.type_name)),
            Some(Element::Ceiling(c)) => m.ceiling_layers_at(c, look.phase()),
            _ => continue,
        };
        let total: f64 = layers.iter().map(|l| l.thickness).sum();
        if total <= 0.0 {
            continue;
        }
        // A shaped floor's or roof's over a level underside: the layers above its variable one from the top, those below it
        // from the bottom, the variable one between; any other's in proportion to their thicknesses.
        let variable = m.variable_under_at(owner, look.phase());
        let fascias = trims.get(&owner).map_or(&[][..], Vec::as_slice);
        d.owner = Some(owner);
        for r in rings {
            if fascias.contains(r) {
                continue;
            }
            // A real floor's cut ring is seldom a quad: walls and foundations joining it step
            // its outline, and `quad` then gave up, so no layer band was drawn at all — a new
            // finish laid in the view's phase never showed in section. Such a ring is banded
            // by height instead: each layer clipped between its levels across the ring.
            // Cut into regions by the rooms of this phase, with a composition of their
            // own somewhere: banded stretch by stretch along the section line, each
            // stretch in the build-up of the region the line is in there (the element's
            // where it is under a wall or in a region without one of its own), washed
            // where a layer is new or demolished in this phase.
            if let Some(e) = m.elements.get(owner)
                && let Some(regions) = crate::room_outline::regions_read(m, e, owner, look.phase())
                && regions.iter().any(|region| region.has_own())
            {
                let (x_lo, x_hi) = r.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), q| (lo.min(q.0), hi.max(q.0)));
                let (zlo, zhi) = r.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), q| (lo.min(q.1), hi.max(q.1)));
                if zhi - zlo > 1e-6 && x_hi - x_lo > 1e-6 {
                    let mut cuts = vec![x_lo, x_hi];
                    for region in regions {
                        for (a, b) in geom::ring_edges(&region.boundary) {
                            if let Some(p) = geom::line_intersection(v.start, v.end, a, b)
                                && geom::dist_to_segment(p, a, b) <= TOL
                            {
                                let t = (p - v.start).dot(u);
                                if x_lo + TOL < t && t < x_hi - TOL {
                                    cuts.push(t);
                                }
                            }
                        }
                    }
                    cuts.sort_by(f64::total_cmp);
                    cuts.dedup_by(|a, b| (*a - *b).abs() <= TOL);
                    for pair in cuts.windows(2) {
                        let (x0, x1) = (pair[0], pair[1]);
                        let at = v.start + u * ((x0 + x1) / 2.0);
                        let region = crate::room_outline::region_holding(m, e, look.phase(), at);
                        let (stretch, statuses) = match region {
                            Some(region) => (
                                crate::room_outline::region_layers(m, e, region, look.phase()),
                                crate::room_outline::region_statuses(m, e, region, look.phase()),
                            ),
                            None => (layers.clone(), Vec::new()),
                        };
                        let sub = geom::clip(&geom::clip(r, |q| q.0 - x0), |q| x1 - q.0);
                        if sub.len() < 3 {
                            continue;
                        }
                        let bounds = crate::model::Variable::bounds(None, &stretch, zhi - zlo);
                        for (k, layer) in stretch.iter().enumerate() {
                            let (Some(&down_top), Some(&down_bottom)) = (bounds.get(k), bounds.get(k + 1)) else { continue };
                            let (top, bottom) = (zhi - down_top, zhi - down_bottom);
                            if top - bottom <= 1e-6 {
                                continue;
                            }
                            let part = geom::clip(&geom::clip(&sub, |q| q.1 - bottom), |q| top - q.1);
                            if part.len() >= 3 {
                                let room = (top - bottom) * d.view.scale;
                                cut_layer(&mut d, m, layer, &part, P2(1.0, 0.0), room);
                                match statuses.get(k) {
                                    Some(crate::model::LayerStatus::Demolished) => demolished_band(&mut d, &look, &part),
                                    Some(crate::model::LayerStatus::New) => new_band(&mut d, &look, &part),
                                    _ => {}
                                }
                                joined.add(owner, &layer.material, &part);
                            }
                            if k > 0 {
                                d.part(Part::Pattern);
                                for (lx0, lx1) in view3d::crossings(&sub, P2(0.0, top), P2(1.0, 0.0)) {
                                    if lx1 - lx0 > 1e-6 {
                                        d.line(&[P2(lx0, top), P2(lx1, top)], Pen::PROJECTION, INK, false);
                                    }
                                }
                                d.part(Part::Cut);
                            }
                        }
                    }
                }
                continue;
            }
            let Some([a0, b0, b1, a1]) = quad(r) else {
                let (zlo, zhi) = r.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), q| (lo.min(q.1), hi.max(q.1)));
                if zhi - zlo <= 1e-6 {
                    continue;
                }
                let bounds = crate::model::Variable::bounds(variable, &layers, zhi - zlo);
                for (k, layer) in layers.iter().enumerate() {
                    let (Some(&down_top), Some(&down_bottom)) = (bounds.get(k), bounds.get(k + 1)) else { continue };
                    let (top, bottom) = (zhi - down_top, zhi - down_bottom);
                    if top - bottom <= 1e-6 {
                        continue;
                    }
                    let part = geom::clip(&geom::clip(r, |q| q.1 - bottom), |q| top - q.1);
                    if part.len() >= 3 {
                        let room = (top - bottom) * d.view.scale;
                        cut_layer(&mut d, m, layer, &part, P2(1.0, 0.0), room);
                        joined.add(owner, &layer.material, &part);
                    }
                    if k > 0 {
                        d.part(Part::Pattern);
                        for (x0, x1) in view3d::crossings(r, P2(0.0, top), P2(1.0, 0.0)) {
                            if x1 - x0 > 1e-6 {
                                d.line(&[P2(x0, top), P2(x1, top)], Pen::PROJECTION, INK, false);
                            }
                        }
                        d.part(Part::Cut);
                    }
                }
                continue;
            };
            // Where each layer starts down from the top at each end.
            let down = |top: P2, bottom: P2| {
                let depth = top.1 - bottom.1;
                crate::model::Variable::bounds(variable, &layers, depth)
                    .into_iter()
                    .map(|x| if depth.abs() > 1e-9 { top + (bottom - top) * (x / depth) } else { top })
                    .collect::<Vec<P2>>()
            };
            let (at_a, at_b) = (down(a1, a0), down(b1, b0));
            for (k, layer) in layers.iter().enumerate() {
                let (Some(&p), Some(&q), Some(&p2), Some(&q2)) = (at_a.get(k), at_b.get(k), at_a.get(k + 1), at_b.get(k + 1)) else {
                    continue;
                };
                let room = (p.1 - p2.1).abs().min((q.1 - q2.1).abs()) * d.view.scale;
                cut_layer(&mut d, m, layer, &[p2, q2, q, p], (q - p).unit(), room);
                joined.add(owner, &layer.material, &[p2, q2, q, p]);
                if k > 0 {
                    d.part(Part::Pattern);
                    d.line(&[p, q], Pen::PROJECTION, INK, false);
                    d.part(Part::Cut);
                }
            }
        }
    }
    // A layer demolished in this view's phase, and one new in it: the band each
    // occupies, in its status override, as a demolished or a new element's cut is. The
    // demolished one stands where it lay, over or under the composition that replaced
    // it; the new one where it was laid.
    for (over, new_work) in [(look.demolished(), false), (look.new_work(), true)] {
        if over.map(|o| &o.cut).is_none_or(|style| style.is_empty()) {
            continue;
        }
        for (&owner, rings) in &cuts {
            // A floor's layer, measured down from its top; a ceiling's, up from its
            // underside. Each as (layer, underside over the level, thickness there).
            let (bands, level): (Vec<(Layer, f64, f64)>, Guid) = match m.elements.get(owner) {
                Some(Element::Floor(f)) => (
                    if new_work { m.floor_new_layers_at(f, look.phase()) } else { m.floor_demolished_layers_at(f, look.phase()) }
                        .into_iter()
                        .map(|(l, top)| {
                            let t = l.thickness.max(0.0) / f.slope.to_radians().cos();
                            (l, top - t, t)
                        })
                        .collect(),
                    f.level,
                ),
                Some(Element::Ceiling(c)) => (
                    if new_work { m.ceiling_new_layers_at(c, look.phase()) } else { m.ceiling_demolished_layers_at(c, look.phase()) }
                        .into_iter()
                        .map(|(l, bottom)| {
                            let t = l.thickness.max(0.0);
                            (l, bottom, t)
                        })
                        .collect(),
                    c.level,
                ),
                _ => continue,
            };
            if bands.is_empty() {
                continue;
            }
            d.owner = Some(owner);
            d.part(Part::Cut);
            for ring in rings {
                let (x0, x1) = ring.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), q| (lo.min(q.0), hi.max(q.0)));
                if x1 - x0 <= 1e-6 {
                    continue;
                }
                for (_layer, bottom, thick) in &bands {
                    let z0 = m.elevation(level) + bottom;
                    let band = [P2(x0, z0), P2(x1, z0), P2(x1, z0 + thick), P2(x0, z0 + thick)];
                    status_band(&mut d, over, &band);
                }
            }
        }
    }
    if !pairs.is_empty() {
        joins::seams(&mut d, m, &pairs, &cuts, &joined, look.phase());
    }
    // What is laid in the ground, cut with it: over the ground's layers, which hide what they are painted over.
    if cuts.keys().any(|id| matches!(m.elements.get(*id), Some(Element::Toposolid(_)))) {
        let laid = |id: Id| match m.elements.get(id) {
            Some(Element::Component(c)) => m.families.get(&c.family).is_some_and(|f| f.category.fitting_of().is_some()),
            Some(e) => crate::routing::preference::routed(e).is_some(),
            None => false,
        };
        let laid: Vec<(Id, &Vec<Vec<P2>>)> = cuts.iter().filter(|(id, _)| laid(**id)).map(|(id, rings)| (*id, rings)).collect();
        for (owner, rings) in &laid {
            d.owner = Some(*owner);
            d.fill(rings, PAPER);
            d.fill(rings, POCHE);
        }
        let pieces: Vec<(Id, Vec<P2>)> = laid.iter().flat_map(|(owner, rings)| rings.iter().map(|r| (*owner, r.clone()))).collect();
        for (owner, runs) in cut_edges(&pieces, 1.0 / d.view.scale, &|_| true) {
            d.owner = Some(owner);
            for run in runs {
                ink_cut(&mut d, &run);
            }
        }
    }
    for (mid, e) in lookup.rare("mass").filter(|id| look.shows(*id)).filter_map(|id| Some((id, m.elements.get(id)?))) {
        if cancelled() {
            return None;
        }
        if !cut_at_line {
            continue;
        }
        let Element::Mass(ms) = e else { continue };
        let (z0, z1) = m.span(ms.level, ms.base_offset, ms.top_level, ms.height);
        d.owner = Some(mid);
        // Lofted, where the line cuts its skin.
        if ms.lofted() {
            for line in
                massing::section_lines(&massing::tris(&ms.footprint(), &ms.top_ring(), (z0, z1)), v.start + u * first, u, last - first)
            {
                let line: Vec<P2> = line.into_iter().map(|q| P2(q.0 + first, q.1)).collect();
                d.dashed(&line, BY_CATEGORY_OWN_COLOUR, MASS, false);
            }
            continue;
        }
        for (s0, s1) in view3d::crossings(&ms.boundary, v.start, u) {
            let (a, b) = (s0.max(first), s1.min(last));
            if b - a > 1e-6 {
                d.dashed(&[P2(a, z0), P2(b, z0), P2(b, z1), P2(a, z1)], BY_CATEGORY_OWN_COLOUR, MASS, true);
            }
        }
    }
    // Each framing member cut, outlined over the layers' patterns: members of one material never run together.
    for (owner, ring) in &members {
        if cancelled() {
            return None;
        }
        d.owner = Some(*owner);
        d.sub(Some("framing"));
        d.line(ring, Pen::PROJECTION, INK, true);
        d.sub(None);
    }
    d.owner = None;
    d.part(Part::Projection);
    let (lo, hi) = shown_heights(m, work, &v, &look, cancelled)?;
    d.heights = Some((lo, hi));
    if v.crop.is_some() {
        let (a, b) = (d.view.px(P2(first, hi)), d.view.px(P2(last, lo)));
        d.crop(a, b, |_| false);
    }
    d.model_under_regions(m.elements.id(id));
    // Each level over as much of its extent as the view sees, a head past each end that has one.
    for (level, from, to) in level_spans(m, work, &v, &look, cancelled)? {
        if cancelled() {
            return None;
        }
        let (from, to) = (from.max(first), to.min(last));
        let Some(l) = m.level(level).filter(|l| from < to && ((lo..=hi).contains(&l.elevation) || v.crop.is_none())) else { continue };
        d.owner = Some(level);
        let t = m.level_type(l);
        let ends = v.level_heads.get(&m.guid(level)).copied().unwrap_or_default();
        let (a, b) = (d.view.px(P2(from, l.elevation)), d.view.px(P2(to, l.elevation)));
        let line = level_line(level_steps(d.px(1.0), (a, b), &ends, &t));
        let heads = End::ALL.into_iter().filter(|end| ends.shows(&t, *end));
        let heads: Vec<(End, (f32, f32))> =
            heads.filter_map(|end| Some((end, *if end == End::Left { line.first() } else { line.last() }?))).collect();
        let dash = d.note_dash(&[12.0, 4.0]);
        d.stroke(line, Pen::PROJECTION, INK, dash, false);
        for (end, at) in heads {
            level_head(&mut d, m, id, l, &t, end, at);
        }
    }
    // Grids running into what it sees: across its line, reaching into its band (past its near clip, within its depth).
    for (grid_id, g, along) in section_grids(m, &v, &look, (first, last)) {
        if cancelled() {
            return None;
        }
        d.owner = Some(grid_id);
        let (bottom, top) = crate::drawing_plane::grid_stands(m, g, (lo, hi));
        grid(&mut d, m, g, (P2(along, bottom), P2(along, top)), look.grid_heads(grid_id), Some(m.guid(id)));
    }
    // Scope boxes its line crosses, where it is in their band: each as far along as its line runs inside, between its heights.
    for box_id in m.rare(crate::scope_box::CATEGORY) {
        let Some(Element::ScopeBox(b)) = m.elements.get(box_id).filter(|_| look.shows(box_id)) else { continue };
        let Some((t0, t1)) = b.chord(v.start, v.end) else { continue };
        if !b.drawn_in(Some(m.guid(id)), true) {
            continue;
        }
        d.owner = Some(box_id);
        let dash = d.note_dash(&SCOPE_BOX_DASH);
        let ring = [P2(t0, b.bottom), P2(t1, b.bottom), P2(t1, b.top), P2(t0, b.top)];
        let px: Vec<(f32, f32)> = ring.iter().map(|p| d.view.px(*p)).collect();
        d.stroke(px, Pen::FINE, SCOPE_BOX, dash, true);
    }
    // Reference planes square to it (Revit's rule: their normal across the way it looks), their trace dashed green over
    // the whole frame and named at its end; one it looks straight at, or askew, has none.
    let look3 = v.looking();
    let mut lettered = Lettered::default();
    let (corner_a, corner_b) = (d.view.mm((0.0, 0.0)), d.view.mm((d.view.width as f32, d.view.height as f32)));
    let (lo_v, hi_v) =
        (P2(corner_a.0.min(corner_b.0), corner_a.1.min(corner_b.1)), P2(corner_a.0.max(corner_b.0), corner_a.1.max(corner_b.1)));
    for plane_id in m.rare("refplane") {
        if cancelled() {
            return None;
        }
        let Some(Element::RefPlane(rp)) = m.elements.get(plane_id).filter(|_| look.shows(plane_id)) else { continue };
        let n = rp.frame().z;
        if (n[0] * look3.0 + n[1] * look3.1).abs() > 1e-6 {
            continue;
        }
        // n·p = n·start over the view's (along, up): a·s + b·z = c.
        let (a, b) = (n[0] * u.0 + n[1] * u.1, n[2]);
        let c = n[0] * (rp.start[0] - v.start.0) + n[1] * (rp.start[1] - v.start.1) + n[2] * rp.start[2];
        let k = a * a + b * b;
        if k < 1e-12 {
            continue;
        }
        let foot = P2(a * c / k, b * c / k);
        let along = P2(-b, a) * (1.0 / k.sqrt());
        let far = 1e7;
        if let Some((p, q)) = clip(foot - along * far, foot + along * far, lo_v, hi_v) {
            // Drawn from its lower or left end, so the name sits at the top or the right.
            let (p, q) = if (q.1 - p.1).abs() > (q.0 - p.0).abs() {
                if q.1 < p.1 { (q, p) } else { (p, q) }
            } else if q.0 < p.0 {
                (q, p)
            } else {
                (p, q)
            };
            d.owner = Some(plane_id);
            let (pa, pb) = (d.view.px(p), d.view.px(q));
            d.stroke(vec![pa, pb], Pen::FINE, REFERENCE_PLANE, Some(vec![10.0, 5.0]), false);
            lettered.traces.push((plane_id, pa, pb));
        }
    }
    // Their names once every trace is known, in the order they were drawn: each inside the frame, by the end it reaches
    // (the trace runs to the frame's edge); crowded there, by the other end, inside the frame too, or beside the trace.
    for (plane_id, pa, pb) in lettered.traces.clone() {
        let Some(Element::RefPlane(rp)) = m.elements.get(plane_id) else { continue };
        d.owner = Some(plane_id);
        let len = (pb.0 - pa.0).hypot(pb.1 - pa.1).max(1e-3);
        let dir = ((pb.0 - pa.0) / len, (pb.1 - pa.1) / len);
        let h = d.px(10.0);
        let room = ((font::width(&rp.name, h) + d.px(16.0)) * dir.0.abs() + (h + d.px(16.0)) * dir.1.abs()).min(len / 2.0);
        let short = (pb.0 - dir.0 * room, pb.1 - dir.1 * room);
        let short_a = (pa.0 + dir.0 * room, pa.1 + dir.1 * room);
        plane_name_px(&mut d, [(pa, short), (pb, short_a)], &rp.name, &mut lettered);
    }
    d.owner = None;
    cut_traces(&mut d, &lettered.boxes);
    if cancelled() {
        return None;
    }
    Some(d)
}

/// A reference plane's name, lettered beyond its end `b` (from `a`), in model points; by its other end, or beside its line,
/// where a name lettered before is in the way ([`plane_name_px`]).
fn plane_name(d: &mut Drawing, a: P2, b: P2, name: &str, lettered: &mut Lettered) {
    let (pa, pb) = (d.view.px(a), d.view.px(b));
    plane_name_px(d, [(pa, pb), (pb, pa)], name, lettered);
}

/// A family's reference lines over a drawing of one of its views (F4), each from one end to the other in the view's
/// millimetres: solid, in the reference planes' green and the thinnest pen, thinner than a plane's dashed trace, as Revit
/// draws them. One seen end on (shorter than a pixel) has nothing to draw. They are owned by nothing: not picked.
pub(crate) fn reference_lines(d: &mut Drawing, lines: &[(P2, P2)]) {
    d.own(None);
    d.part(Part::Projection);
    for &(a, b) in lines {
        let (pa, pb) = (d.view.px(a), d.view.px(b));
        if (pb.0 - pa.0).hypot(pb.1 - pa.1) >= 1.0 {
            d.stroke(vec![pa, pb], Pen::HAIRLINE, REFERENCE_PLANE, None, false);
        }
    }
}

/// A family's model lines over its own views, `lines` in the view's mm: thin and dark, as the family's lines are.
pub(crate) fn family_model_lines(d: &mut Drawing, lines: &[(P2, P2)]) {
    d.own(None);
    d.part(Part::Projection);
    for &(a, b) in lines {
        let (pa, pb) = (d.view.px(a), d.view.px(b));
        if (pb.0 - pa.0).hypot(pb.1 - pa.1) >= 1.0 {
            d.stroke(vec![pa, pb], Pen::PROJECTION, INK, None, false);
        }
    }
}

/// What a drawing's reference-plane names are placed among: the boxes the names lettered so far take up, in pixels
/// (`[left, top, right, bottom]`), and every plane's trace it draws, each with its plane, in pixels.
#[derive(Default)]
struct Lettered {
    boxes: Vec<[f32; 4]>,
    traces: Vec<Trace>,
    /// What else a name keeps off, which cuts no trace: the elevation marks.
    marks: Vec<[f32; 4]>,
    /// Of `boxes`, the names lettered on their own trace (beyond an end, or slid in along it), which a plan cuts it under.
    on_trace: Vec<[f32; 4]>,
    /// The lines a name keeps off as it keeps off a mark: a plan's forms' outlines, in pixels.
    lines: Vec<((f32, f32), (f32, f32))>,
}

/// A reference plane's trace in a drawing: the plane, and its ends in pixels.
type Trace = (Id, (f32, f32), (f32, f32));

/// How many steps along its trace a crowded reference plane's name is tried at, beside it, by each end and on each side.
const NAME_STEPS: usize = 3;
/// How many steps in along its trace a reference plane's name is slid from beyond an end an elevation mark stands at.
const SLIDE_STEPS: usize = 8;

/// A reference plane's name, in the planes' green, lettered just beyond the end of its trace (pixels): `ends[0]` the end it
/// goes by alone, `ends[1]` the other, each as (from, to), lettered beyond `to`. Where it would overlap a name `lettered`
/// before, as two planes close together would have them, it goes beyond the other end; crowded there too, it goes beside
/// its trace, its box a hair off the line just inside an end: by the first end, on one side then the other, then by the
/// other end, then a name's extent and a gap further in, [`NAME_STEPS`] times. The first place clear of the other names and
/// of the other planes' traces inside the picture is taken (else the first clear of the names inside it, else the first
/// clear of them; else where it goes alone). Where a trace runs on under a name (its own beyond its end, in an elevation
/// whose traces reach the frame), [`cut_traces`] stops it short of the name. So a name always touches its own plane's line, never stands
/// where it could be read as another's, and a plane alone is named as it always was.
fn plane_name_px(d: &mut Drawing, ends: [((f32, f32), (f32, f32)); 2], name: &str, lettered: &mut Lettered) {
    if name.is_empty() {
        return;
    }
    let h = d.px(10.0);
    let w = font::width(name, h);
    let (gap, hair) = (d.px(6.0), d.px(2.0));
    let axes = |e: usize| {
        let (a, b) = ends[e];
        let len = (b.0 - a.0).hypot(b.1 - a.1).max(1e-3);
        (b, ((b.0 - a.0) / len, (b.1 - a.1) / len))
    };
    let boxed = |at: (f32, f32)| (at, [at.0 - w / 2.0, at.1 - h / 2.0, at.0 + w / 2.0, at.1 + h / 2.0]);
    // Beyond each end, along the trace: for an upright trace, its half height is enough.
    let beyond = |e: usize| {
        let (b, dir) = axes(e);
        let reach = (w / 2.0 + gap) * dir.0.abs() + (h / 2.0 + gap) * dir.1.abs();
        boxed((b.0 + dir.0 * reach, b.1 + dir.1 * reach))
    };
    // Beside the trace by end `e`, on `side` (1 or -1), `n` steps in from it.
    let beside = |e: usize, side: f32, n: usize| {
        let (b, dir) = axes(e);
        let across = (-dir.1 * side, dir.0 * side);
        let along = (w / 2.0) * dir.0.abs() + (h / 2.0) * dir.1.abs();
        let off = (w / 2.0) * across.0.abs() + (h / 2.0) * across.1.abs() + hair;
        let back = along + (2.0 * along + gap) * n as f32;
        boxed((b.0 - dir.0 * back + across.0 * off, b.1 - dir.1 * back + across.1 * off))
    };
    // On the trace by end `e`, slid `n` steps back along it from beyond the end (in from an elevation mark beyond it);
    // the trace is cut under it, as beyond its end.
    let slid = |e: usize, n: usize| {
        let ((at, _), dir) = (beyond(e), axes(e).1);
        let step = (w / 4.0 + gap) * dir.0.abs() + (h / 2.0 + gap) * dir.1.abs();
        boxed((at.0 - dir.0 * step * n as f32, at.1 - dir.1 * step * n as f32))
    };
    let marked = |r: &[f32; 4]| lettered.marks.iter().any(|o| !(r[2] <= o[0] || o[2] <= r[0] || r[3] <= o[1] || o[3] <= r[1]));
    // Slid no further in than its trace is long.
    let slides = |e: usize| {
        let (a, b) = ends[e];
        let (len, dir) = ((b.0 - a.0).hypot(b.1 - a.1), axes(e).1);
        let step = (w / 4.0 + gap) * dir.0.abs() + (h / 2.0 + gap) * dir.1.abs();
        (1..=SLIDE_STEPS).take_while(move |n| step * *n as f32 <= len)
    };
    let mut places = vec![beyond(0)];
    // Only a mark in the way beyond the end: in from it along the trace, before the other end.
    if marked(&beyond(0).1) {
        places.extend(slides(0).map(|n| slid(0, n)));
    }
    places.push(beyond(1));
    if marked(&beyond(1).1) {
        places.extend(slides(1).map(|n| slid(1, n)));
    }
    // Those so far are on the trace, or beyond its end; the rest, beside it.
    let on = places.len();
    for n in 0..NAME_STEPS {
        for e in 0..2 {
            places.extend([beside(e, 1.0, n), beside(e, -1.0, n)]);
        }
    }
    let clear = |r: &[f32; 4]| {
        lettered.boxes.iter().chain(&lettered.marks).all(|o| r[2] <= o[0] || o[2] <= r[0] || r[3] <= o[1] || o[3] <= r[1])
            && !lettered.lines.iter().any(|(a, b)| clips(*a, *b, (r[0], r[1]), (r[2], r[3])))
    };
    // Moved, a name also keeps off every other plane's trace, so it can't be read as that one's.
    let own = d.owner;
    let apart =
        |r: &[f32; 4]| clear(r) && !lettered.traces.iter().any(|(id, a, b)| Some(*id) != own && clips(*a, *b, (r[0], r[1]), (r[2], r[3])));
    let (width, height) = (d.view.width as f32, d.view.height as f32);
    let inside = |r: &[f32; 4]| r[0] >= 0.0 && r[1] >= 0.0 && r[2] <= width && r[3] <= height;
    let (k, (at, r)) = if clear(&places[0].1) {
        (0, places[0])
    } else {
        let find = |ok: &dyn Fn(&[f32; 4]) -> bool| places.iter().position(|(_, r)| ok(r));
        let k = find(&|r| apart(r) && inside(r)).or_else(|| find(&|r| clear(r) && inside(r))).or_else(|| find(&|r| clear(r))).unwrap_or(0);
        (k, places[k])
    };
    lettered.boxes.push(r);
    if k < on {
        lettered.on_trace.push(r);
    }
    d.text(name, at, h, REFERENCE_PLANE);
}

/// Every reference plane's trace of `d` cut where a name `lettered` lies on it, a gap round the name: a trace stops short of
/// its own name, as Revit's runs up to it, and passes under no other plane's.
fn cut_traces(d: &mut Drawing, names: &[[f32; 4]]) {
    if names.is_empty() {
        return;
    }
    // A gap round the name, however small the view letters it.
    let gap = d.px(3.0).max(4.0);
    let boxes: Vec<[f32; 4]> = names.iter().map(|r| [r[0] - gap, r[1] - gap, r[2] + gap, r[3] + gap]).collect();
    d.mark();
    d.subs.resize(d.prims.len(), None);
    let mut next = 0;
    while next < d.prims.len() {
        let i = next;
        next += 1;
        let Prim::Line { pts, dash: Some(_), color, .. } = &d.prims[i] else { continue };
        if *color != REFERENCE_PLANE || pts.len() != 2 || d.parts.get(i) == Some(&Part::Text) {
            continue;
        }
        let (a, b) = (pts[0], pts[1]);
        // The parts of the line, 0 to 1 along it, inside each box.
        let mut out: Vec<(f32, f32)> = Vec::new();
        for r in &boxes {
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let (mut t0, mut t1) = (0.0f32, 1.0f32);
            let mut hit = true;
            for (p, q) in [(-dx, a.0 - r[0]), (dx, r[2] - a.0), (-dy, a.1 - r[1]), (dy, r[3] - a.1)] {
                if p == 0.0 {
                    if q < 0.0 {
                        hit = false;
                    }
                } else if p < 0.0 {
                    t0 = t0.max(q / p);
                } else {
                    t1 = t1.min(q / p);
                }
            }
            if hit && t0 < t1 {
                out.push((t0, t1));
            }
        }
        if out.is_empty() {
            continue;
        }
        out.sort_by(|x, y| x.0.total_cmp(&y.0));
        let mut keep: Vec<(f32, f32)> = Vec::new();
        let mut from = 0.0f32;
        for (t0, t1) in out {
            if t0 > from {
                keep.push((from, t0));
            }
            from = from.max(t1);
        }
        if from < 1.0 {
            keep.push((from, 1.0));
        }
        let at = |t: f32| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
        // A stub left between a name and the frame's edge goes too: the trace ends at its name.
        let least = d.px(16.0).max(12.0);
        let mut pieces =
            keep.into_iter().filter(|(t0, t1)| (t1 - t0) * (b.0 - a.0).hypot(b.1 - a.1) > least).map(|(t0, t1)| vec![at(t0), at(t1)]);
        let Some(first) = pieces.next() else { continue };
        let rest: Vec<Vec<(f32, f32)>> = pieces.collect();
        let template = d.prims[i].clone();
        if let Prim::Line { pts, .. } = &mut d.prims[i] {
            *pts = first;
        }
        let cap = d.cap(i);
        let (owner, part, pen, sub, stage, drawer) = (d.owners[i], d.parts[i], d.pens[i], d.subs[i], d.stages[i], d.drawers[i]);
        for piece in rest {
            let Prim::Line { width, color, dash, closed, .. } = template.clone() else { continue };
            d.prims.insert(next, Prim::Line { pts: piece, width, color, dash, closed });
            d.owners.insert(next, owner);
            d.parts.insert(next, part);
            d.pens.insert(next, pen);
            d.subs.insert(next, sub);
            if !d.caps.is_empty() || cap != crate::lines::LineCap::Round {
                d.caps.resize(d.prims.len() - 1, crate::lines::LineCap::Round);
                d.caps.insert(next, cap);
            }
            d.stages.insert(next, stage);
            d.drawers.insert(next, drawer);
            next += 1;
        }
    }
}

/// Tag `t`, not in the model yet, as section or elevation `id` seen through `view` would draw it, owned by the next id: what a
/// tool shows before the click. None where the view doesn't see what it names.
pub fn section_tag_sketch(m: &Model, id: Id, view: View, t: &Tag) -> Option<Drawing> {
    m.section_geometry(id)?;
    if t.note.is_none() {
        m.elements.id(t.host).filter(|h| m.tag_seen_in(id, *h))?;
    }
    let anchor = m.tag_anchor(t)?;
    let mut d = Drawing::new(view);
    d.owner = Some(m.next_id);
    d.k = annotation(m, id, view);
    let n = scale_of(m, id);
    (d.weights, d.paper) = (m.line_weights().at(n), paper_of(n, view.scale));
    // In its parent's coordinates, as `section_finish_cancellable` draws what a detail holds.
    if let Some(Element::DetailView(dv)) = m.elements.get(id) {
        d.view.cx += dv.region[0].0;
    }
    tag_at(&mut d, m, t, &crate::rooms::Rooms::new(m), (anchor, tag_turn(m, t, 0.0)), true);
    Some(d)
}

fn section_finish(m: &Model, id: Id, d: Drawing, titled: bool, picture: Option<&Image>, projected: Option<&Drawing>) -> Drawing {
    let view = d.view;
    section_finish_cancellable(m, id, d, titled, picture, projected, &|| false).unwrap_or_else(|| Drawing::new(view))
}

fn section_finish_cancellable(
    m: &Model,
    id: Id,
    mut d: Drawing,
    titled: bool,
    picture: Option<&Image>,
    projected: Option<&Drawing>,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Option<Drawing> {
    if cancelled() {
        return None;
    }
    let Some(v) = m.section_geometry(id) else { return Some(d) };
    let (lookup, look) = (m.lookup(), Look::of(m, id));
    // A detail of a section keeps its annotation in its parent's coordinates: its own view starts where its region does,
    // so what is drawn in it moves back by that much.
    let shift = section_shift(m, id);
    d.view.cx += shift;
    // What is drawn in it, from what points at it: its regions, notes, details and spot elevations.
    let own: Vec<(Id, &Element)> =
        lookup.referrers(&m.guid(id)).filter(|id| look.shows(*id)).filter_map(|id| Some((id, m.elements.get(id)?))).collect();
    // Pictures in front of the model, then filled regions over them, both under the annotation.
    for &(nid, e) in &own {
        if let Element::Image(im) = e
            && im.front
            && im.view.is_some_and(|v| m.same(v, id))
        {
            d.owner = Some(nid);
            image(&mut d, m, im);
        }
    }
    // The rooms its tags name, found once and only when one does.
    let mut rooms = None;
    // Filled regions over the model and those pictures, under the annotation; or, in a view whose detail elements were arranged
    // (`draw_order.rs`), all of those, bottom first.
    let arranged = crate::draw_order::arranged(m, own.iter().copied());
    let stack: Vec<(Id, &Element)> = if arranged {
        crate::draw_order::sort(m, own.iter().copied())
            .into_iter()
            .flat_map(|(id, e)| crate::draw_order::drawn(m, id, e))
            .filter(|(id, _)| look.shows(*id))
            .collect()
    } else {
        Vec::new()
    };
    // Its annotation crop, in the terms its annotation is placed in: along the line, and up.
    let noted = crate::annotation_crop::Shown::of(m, id);
    let letters = |t: Id| look.shows(t) && matches!(m.elements.get(t), Some(Element::Tag(t)) if noted_head(m, &noted, t));
    for &(nid, e) in if arranged { &stack } else { &own } {
        if cancelled() {
            return None;
        }
        d.owner = Some(nid);
        match e {
            Element::FilledRegion(r) if m.same(r.view, id) => filled_region(&mut d, m, r),
            Element::DetailLine(l) if arranged && m.same(l.view, id) => detail_line(&mut d, m, l),
            Element::RepeatingDetail(r) if arranged && m.same(r.view, id) => detail_members(&mut d, m, &r.members(m), false),
            Element::Annotation(a) if arranged && m.same(a.view, id) && noted.takes(a.at) => annotation_symbol(&mut d, m, a, false),
            _ => {}
        }
    }
    for &(nid, e) in &own {
        if cancelled() {
            return None;
        }
        if arranged && crate::draw_order::stacked(m, e).is_some() {
            // A cloud was drawn at its place in the order; its tag stands over them all.
            cloud_tags(&mut d, m, nid, letters);
            continue;
        }
        d.owner = Some(nid);
        match e {
            Element::Text(n) if m.same(n.view, id) && noted.takes(n.at) && opaque_note(m, e).is_none() => note(&mut d, m, n),
            Element::Annotation(a) if m.same(a.view, id) && noted.takes(a.at) => annotation_symbol(&mut d, m, a, false),
            Element::Table(t) if m.same(t.view, id) && noted.takes(t.at) => table::draw(&mut d, m, t),
            Element::GraphicLegend(g) if m.same(g.view, id) => table::draw_graphic_legend(&mut d, m, g),
            Element::Dimension(dm) if dm.view.is_some_and(|v| m.same(v, id)) && noted.takes(dm.at) => dimension(&mut d, m, dm),
            Element::DetailLine(l) if m.same(l.view, id) => {
                detail_line(&mut d, m, l);
                cloud_tags(&mut d, m, nid, letters);
            }
            Element::RepeatingDetail(r) if m.same(r.view, id) => detail_members(&mut d, m, &r.members(m), false),
            // Its callouts' boundaries and marks, in the section or elevation they are fragments of.
            Element::DetailView(dv) if m.same(dv.parent, id) => {
                detail_boundary(&mut d, dv);
                detail_mark(&mut d, m, nid, dv);
            }
            // A tag of what the view sees, pointing at it in the view's drawing plane.
            Element::Tag(t) if section_letters(m, id, &noted, t) => {
                if let Some(anchor) = m.tag_anchor(t) {
                    let rooms = rooms.get_or_insert_with(|| crate::rooms::Rooms::new(m));
                    tag_at(&mut d, m, t, rooms, (anchor, tag_turn(m, t, 0.0)), false);
                }
            }
            // A spot slope reads a plan's floor or roof; a section has none to show.
            Element::Spot(sp) if m.same(sp.view, id) && !sp.slope => {
                let z = m.spot_value(sp).unwrap_or(sp.at.1);
                let anchor = P2(sp.at.0, z);
                if noted.takes(anchor) {
                    let at = d.view.px(anchor);
                    spot_mark(&mut d, m, sp, at, anchor);
                }
            }
            _ => {}
        }
    }
    for &(nid, e) in &own {
        if let Some(n) = opaque_note(m, e)
            && m.same(n.view, id)
            && noted.takes(n.at)
        {
            d.owner = Some(nid);
            note(&mut d, m, n);
        }
    }
    // The model's own marks are in the detail's coordinates, not its parent's.
    d.view.cx -= shift;
    // Site's three points, where the view's graphics show them: along the line from its start, and up.
    let graphics = crate::graphics::graphics_of(m, id).map_or_else(Default::default, |g| g.resolved(m).into_owned());
    let u = (v.end - v.start).unit();
    origin_marks(&mut d, m, |c| !graphics.hides(c), |q: [f64; 3]| Some(P2((P2(q[0], q[1]) - v.start).dot(u), q[2])));
    d.owner = None;
    d.by_category(&m.line_patterns, |o, sub| style_of(m, o, sub));
    system_colours(&mut d, m);
    look.dress(&mut d);
    for (i, owner) in d.regions.picture_owners.take().into_iter().flatten() {
        if let Some(o) = d.owners.get_mut(i) {
            *o = owner;
        }
    }
    d.weigh(|o| annotates(m, o));
    let key = m.guid(id);
    let ids = revision_clouds::targets(m, key);
    if m.has_element_clouds() && !cancelled() {
        let crop = revision_clouds::crop(m, key, d.view);
        let mut bounds = revision_clouds::Bounds::new();
        if !ids.is_empty() {
            revision_clouds::drawn(&mut bounds, &d, crop, |id| ids.contains(&id));
            if let Some(projected) = projected {
                revision_clouds::drawn(&mut bounds, projected, crop, |id| ids.contains(&id));
            }
            if let Some(image) = picture {
                let scale = P2(
                    f64::from(d.view.width) / f64::from(image.view_width.max(1)),
                    f64::from(d.view.height) / f64::from(image.view_height.max(1)),
                );
                revision_clouds::pictured(&mut bounds, image, &ids, (P2(0.0, 0.0), scale), crop);
            }
        }
        revision_clouds::append_2d(&mut d, m, key, &bounds, crop, false);
    }
    if titled {
        section_title(&mut d, &v.name);
    }
    (!cancelled()).then_some(d)
}

/// A section's or an elevation's `name` lettered at the bottom left of its drawing, as an image of it has it.
fn section_title(d: &mut Drawing, name: &str) {
    let at = (24.0 + font::width(name, 16.0) / 2.0, d.view.height as f32 - 26.0);
    d.text_turned(name, at, 16.0, 0.0, INK);
}

/// The pictures placed in section, elevation or detail `id` that its `look` shows.
fn section_images<'a>(m: &'a Model, id: Id, look: &Look) -> impl Iterator<Item = (Id, &'a crate::model::PlacedImage)> + use<'a> {
    let on = |i: Id| match m.elements.get(i)? {
        Element::Image(im) if im.level.is_none() && im.view.is_some_and(|v| m.same(v, id)) => Some((i, im)),
        _ => None,
    };
    let shown: Vec<_> = m.lookup().referrers(&m.guid(id)).filter(|i| look.shows(*i)).filter_map(on).collect();
    shown.into_iter()
}

/// The pictures at the back of section, elevation or detail `id`: those placed in it behind the model.
fn section_backs(m: &Model, id: Id) -> Vec<(Id, &crate::model::PlacedImage)> {
    section_images(m, id, &Look::of(m, id)).filter(|(_, im)| !im.front).collect()
}

/// Whether section, elevation or detail `id` holds a picture at its back, so its own picture's paper is clear
/// ([`section_behind`]).
pub fn section_has_behind(m: &Model, id: impl Key) -> bool {
    m.elements.id(id).is_some_and(|id| m.plan_level(id).is_none() && !section_backs(m, id).is_empty())
}

/// What stands behind the model in section, elevation or detail `id` through `view`: the pictures placed at its back, drawn
/// under its own picture, whose paper is then clear ([`Image::clear_paper`]). None where it holds none, and its picture is
/// drawn as it always was.
pub fn section_behind(m: &Model, id: impl Key, view: View) -> Option<Drawing> {
    let id = m.elements.id(id)?;
    let backs = section_backs(m, id);
    if backs.is_empty() || m.plan_level(id).is_some() {
        return None;
    }
    let mut d = Drawing::new(view);
    d.view.cx += section_shift(m, id);
    for (i, im) in backs {
        d.own(Some(i));
        image(&mut d, m, im);
    }
    d.own(None);
    d.view = view;
    Some(d)
}

/// How far along its parent's line a detail of a section starts, mm: what is drawn in it is kept in its parent's coordinates.
/// 0 in a section or an elevation itself.
pub fn section_shift(m: &Model, id: impl Key) -> f64 {
    match m.elements.get(id) {
        Some(Element::DetailView(v)) if m.plan_level(v.parent).is_none() => v.region[0].0,
        _ => 0.0,
    }
}

/// Section or elevation `id` through `view`, as a PNG: its picture, and its drawing over it.
pub fn section_png(m: &Model, id: impl Key, view: View) -> Result<Vec<u8>, String> {
    section_png_noted(m, id, view).map(|(png, _)| png)
}

/// [`section_png`], and what its drawing could not draw as asked ([`Drawing::notes`]).
pub fn section_png_noted(m: &Model, id: impl Key, view: View) -> Result<(Vec<u8>, Vec<String>), String> {
    let w = SectionWork::new_for_view(m, id);
    let mut image = section_picture_in(m, &w, id, view, &[]).ok_or_else(|| format!("{id} is not a section or an elevation"))?;
    let size = tiny_skia::IntSize::from_wh(image.width, image.height).ok_or("the image size is out of range")?;
    let drawing = section_in(m, &w, id, view, annotation(m, id, view), scale_of(m, id), Some(&image));
    let mut pm = match section_behind(m, id, view) {
        Some(behind) => {
            image.clear_paper();
            let mut under = Pixmap::new(image.width, image.height).ok_or("the image size is out of range")?;
            under.fill(tiny_skia::Color::from_rgba8(PAPER.0, PAPER.1, PAPER.2, 255));
            paint(&mut under, &behind, Transform::identity(), None);
            let model = Pixmap::from_vec(image.rgba, size).ok_or("the image size is out of range")?;
            under.draw_pixmap(0, 0, model.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
            under
        }
        None => Pixmap::from_vec(image.rgba, size).ok_or("the image size is out of range")?,
    };
    paint(&mut pm, &drawing, Transform::identity(), None);
    Ok((pm.encode_png().map_err(|e| e.to_string())?, drawing.notes))
}

/// The plan of `level` as `view` shows it: what a canvas that pans and zooms draws.
pub fn draw(m: &Model, level: impl Key, view: View) -> Drawing {
    draw_plan(m, level, view, false, annotation(m, level, view), scale_of(m, level), false)
}

/// [`draw`] of what may show near `view`: the elements whose boxes in plan meet what it shows grown by its own size each way
/// (and [`NEAR_SLACK`]), and every one of no box (rooms, annotation, the kinds a project has few of). Within that the drawing
/// is the whole plan's, so a view moved by less than its size still shows the plan; farther, nothing. The window draws this:
/// a tower's storey zoomed in on a room drew every one of its ten thousand elements at each edit.
pub fn draw_near(m: &Model, level: impl Key, view: View) -> Drawing {
    draw_plan_near(m, level, view, false, annotation(m, level, view), scale_of(m, level), false, near_box(&view))
}

/// [`draw_near`], or [`draw_ceiling_near`] where `ceiling`, drawn again from `kept`, the draw of the same view before, where it can:
/// what an edit changed drawn again, and what is near it or points at it, the rest kept. The same drawing either makes, primitive
/// for primitive; and what to draw the next from. A tower's storey edited where all of it shows drew its seventy thousand
/// primitives again at each edit.
pub fn draw_near_kept(
    m: &std::sync::Arc<Model>,
    level: impl Key,
    view: View,
    ceiling: bool,
    kept: Option<PlanKept>,
) -> (Drawing, PlanKept) {
    let how = again::How {
        key: m.guid(level),
        view,
        up: ceiling,
        k: annotation(m, level, view),
        n: scale_of(m, level),
        titled: false,
        near: near_box(&view),
    };
    again::draw_kept(m, how, kept)
}

/// [`draw_ceiling`] of what may show near `view`, as [`draw_near`].
pub fn draw_ceiling_near(m: &Model, level: impl Key, view: View) -> Drawing {
    draw_plan_near(m, level, view, true, annotation(m, level, view), scale_of(m, level), false, near_box(&view))
}

/// [`draw_near`], or [`draw_ceiling_near`] where `ceiling`, of what may show in `view` alone, for a view nothing pans.
pub(crate) fn draw_just(m: &Model, level: impl Key, view: View, ceiling: bool) -> Drawing {
    draw_plan_near(m, level, view, ceiling, annotation(m, level, view), scale_of(m, level), false, grown_box(&view, 0.0))
}

/// [`draw_just`] of elements `ids` alone, those of them the plan shows by their heights: what the whole plan draws of them, but for the
/// joins of walls left out.
pub(crate) fn draw_only(m: &Model, level: impl Key, view: View, ceiling: bool, ids: &std::collections::BTreeSet<Id>) -> Drawing {
    let key = m.guid(level);
    let of = m.plan_level(key).map_or(key, |l| m.guid(l));
    m.lookup();
    let range = plan_range_of(m, key, of, ceiling);
    let components = plan_components(m, of, &range, ceiling, None, true);
    let asked = ids.iter().filter_map(|id| Some((*id, m.elements.get(*id)?)));
    let elements: Vec<(Id, &Element)> = if ceiling { asked.collect() } else { plan_filter(m, key, of, &range, &components, asked) };
    let only = elements.iter().map(|(id, _)| *id).collect();
    // A drawing brought in is drawn with what lies under the rest, and letters as any other.
    let under = ids.iter().any(|id| matches!(m.elements.get(*id), Some(Element::CadImport(_))));
    let redraw = Redraw { components: &components, elements, only, outlines: Vec::new(), coloured: false, under, base: None };
    let raw = plan_raw(m, key, view, ceiling, annotation(m, key, view), scale_of(m, key), true, None, Some(redraw));
    plan_finish(m, key, ceiling, false, raw.d, &raw.underlay)
}

/// How far past its box an element may draw in a plan, mm: a door's swing, a mitre, a symbol past its form.
const NEAR_SLACK: f64 = 3000.0;
/// How far past its points a tag may draw, mm of the plan's paper: the span line a beam's tag family draws from its middle, a
/// long label. On paper, so however large the scale no more tags are near a view than a sheet that size holds. Of the tags this far,
/// those that draw nothing near the view are left out once drawn.
const TAG_REACH: f64 = 200.0;

/// The tags of room or area `id` in plan `key`, or its ceiling plan where `up`.
fn tags_of(m: &Model, id: Id, (key, up): (Guid, bool)) -> Vec<(Id, &Tag)> {
    let lookup = m.lookup();
    let tag = |tag: Id| match m.elements.get(tag) {
        Some(e @ Element::Tag(t)) if m.annotation_in(e, key, up) => Some((tag, t)),
        _ => None,
    };
    lookup.referrers(&m.guid(id)).filter_map(tag).collect()
}

/// How far under a room's or an area's point the word `half` its width each way that it has no area goes: `rest`, or under the tags
/// of it, in `boxes`, whose words would lie on it.
fn under_tags(boxes: impl Iterator<Item = [f32; 4]>, half: f32, rest: f32) -> f32 {
    boxes.filter(|b| b[0] < half && b[2] > -half && b[1] < 20.0 && b[3] > 8.0).fold(rest, |y, b| b[3].max(y - 8.0) + 8.0)
}

/// Whether plan `key`, or its ceiling plan where `up`, shows `host` as far as a tag in it goes. What is of its level, or stands in a wall
/// of it, it is taken to; what is of another (a column through several storeys) shows while the plan's range reaches it.
fn plan_shows_host(m: &Model, (key, up): (Guid, bool), host: Id) -> bool {
    let (Some(e), Some(level)) = (m.elements.get(host), m.plan_level(key).map(|l| m.guid(l))) else { return false };
    let at_home = m.level_of(e) == Some(level)
        || match e {
            Element::Door(o) | Element::Window(o) => m.wall(o.host).is_some_and(|w| w.level == level),
            // The stair that ends here, or passes.
            Element::Stair(st) => st.top_level == Some(level) || m.storeys(st).iter().any(|s| s.0 == level),
            _ => m.cloud(host).is_some(),
        };
    if at_home {
        return true;
    }
    // By its heights alone where those say it: this is asked at each draw.
    let by_heights = matches!(e, Element::Wall(_) | Element::Door(_) | Element::Window(_) | Element::Component(_))
        || ((e.column().is_some() || e.run().is_some()) && !matches!(e, Element::Curb(_)));
    if up || !by_heights {
        return shown_in_plan(m, key, up).contains(&host);
    }
    let range = plan_range_of(m, key, level, false);
    let components = match e {
        // Those about it, not the plan's all.
        Element::Component(_) => plan_components(m, level, &range, false, plan_box(m, host, e), true),
        _ => component_index::Candidates::new(),
    };
    !plan_filter(m, key, level, &range, &components, std::iter::once((host, e))).is_empty()
}

/// Whether plan `key`, or its ceiling plan where `up`, letters `t`, the tag `e`, which its graphics show: one of its own, of what it
/// shows, standing where its annotation crop, `noted`, takes it. A cloud's goes by its revision's Show.
fn plan_letters(m: &Model, (key, up): (Guid, bool), look: &Look, noted: &crate::annotation_crop::Shown, (e, t): (&Element, &Tag)) -> bool {
    m.annotation_in(e, key, up)
        && (t.note.is_some()
            || m.elements
                .id(t.host)
                .is_some_and(|h| look.shows(h) && crate::areas::drawn_in(m, key, h) && plan_shows_host(m, (key, up), h)))
        && m.cloud(t.host).is_none_or(|l| m.cloud_tag_shown(l))
        && noted.tag(m, t)
}

/// Whether section or elevation `id`, or a detail of one, letters tag `t`, which its graphics show: one of its own, of what it sees,
/// standing where its annotation crop, `noted`, takes it.
fn section_letters(m: &Model, id: Id, noted: &crate::annotation_crop::Shown, t: &Tag) -> bool {
    t.view.is_some_and(|v| m.same(v, id))
        && (t.note.is_some() || m.elements.id(t.host).is_some_and(|h| m.tag_seen_in(id, h)))
        && noted_head(m, noted, t)
}

/// Whether tag `t` of a view that isn't a plan stands where that view's annotation crop, `noted`, takes it.
fn noted_head(m: &Model, noted: &crate::annotation_crop::Shown, t: &Tag) -> bool {
    m.tag_head(t).is_some_and(|(_, head)| noted.takes(head))
}

/// Those of `tags` that view `key` letters (its ceiling plan, where `up`): what its draw asks of each ([`plan_letters`],
/// [`section_letters`]), with nothing drawn.
pub(crate) fn tags_lettered(m: &Model, key: impl Key, up: bool, tags: impl IntoIterator<Item = Id>) -> Vec<Id> {
    let Some(id) = m.elements.id(key) else { return Vec::new() };
    let (key, look, vertical) = (m.guid(id), Look::of(m, id), m.vertical_view(id));
    let noted = if up { crate::annotation_crop::Shown::all() } else { crate::annotation_crop::Shown::of(m, key) };
    let lettered = |tag: &Id| match m.elements.get(*tag) {
        Some(Element::Tag(t)) if vertical => section_letters(m, id, &noted, t),
        Some(e @ Element::Tag(t)) => plan_letters(m, (key, up), &look, &noted, (e, t)),
        _ => false,
    };
    tags.into_iter().filter(|id| look.shows(*id) && lettered(id)).collect()
}

/// What `view` shows in plan, grown by its own size each way and [`NEAR_SLACK`]; none where it isn't finite.
fn near_box(view: &View) -> Option<[f64; 4]> {
    grown_box(view, 1.0)
}

/// What `view` shows in plan, grown by `times` its own size each way and [`NEAR_SLACK`].
fn grown_box(view: &View, times: f64) -> Option<[f64; 4]> {
    let (w, h) = (view.width as f32, view.height as f32);
    let corners = [view.mm((0.0, 0.0)), view.mm((w, 0.0)), view.mm((0.0, h)), view.mm((w, h))];
    let lo = corners.iter().fold(P2(f64::INFINITY, f64::INFINITY), |a, p| P2(a.0.min(p.0), a.1.min(p.1)));
    let hi = corners.iter().fold(P2(f64::NEG_INFINITY, f64::NEG_INFINITY), |a, p| P2(a.0.max(p.0), a.1.max(p.1)));
    let (gx, gy) = (times * (hi.0 - lo.0) + NEAR_SLACK, times * (hi.1 - lo.1) + NEAR_SLACK);
    let b = [lo.0 - gx, lo.1 - gy, hi.0 + gx, hi.1 + gy];
    b.iter().all(|v| v.is_finite()).then_some(b)
}

/// Those of `elements` whose boxes in plan `key` meet `near` ([`plan_box`]), a tag's grown by [`TAG_REACH`], and those of no box, in
/// order; all of them, none. Each asked on its own, on every core.
fn near_only<'a>(m: &Model, key: Guid, elements: Vec<(Id, &'a Element)>, near: Option<[f64; 4]>) -> Vec<(Id, &'a Element)> {
    use rayon::prelude::*;
    let Some(b) = near else { return elements };
    let reach = TAG_REACH * scale_of(m, key);
    let meets = |x: [f64; 4], by: f64| x[0] - by <= b[2] && b[0] <= x[2] + by && x[1] - by <= b[3] && b[1] <= x[3] + by;
    let near = |id: Id, e: &Element| match e {
        Element::Component(_) => true,
        Element::Tag(_) => plan_box(m, id, e).is_none_or(|x| meets(x, reach)),
        _ => plan_box(m, id, e).is_none_or(|x| meets(x, 0.0)),
    };
    elements.into_par_iter().filter(|(id, e)| near(*id, e)).collect()
}

/// The box an element takes in plan, `[x0, y0, x1, y1]`, before what [`NEAR_SLACK`] allows: a wall's location line and
/// thickness, a door's or window's wall's, a floor's, ceiling's or roof's outline, a column's, run's or component's box;
/// none for the rest, which a plan near a view draws whatever it is.
pub(crate) fn plan_box(m: &Model, id: Id, e: &Element) -> Option<[f64; 4]> {
    let of_wall = |w: &crate::model::Wall| {
        let [lo, hi] = walls::Axis::of(w).extent();
        let t = m.thickness(w).abs();
        [lo.0.min(hi.0) - t, lo.1.min(hi.1) - t, lo.0.max(hi.0) + t, lo.1.max(hi.1) + t]
    };
    let of_ring = |ring: &[P2]| {
        let first = ring.first()?;
        Some(ring.iter().fold([first.0, first.1, first.0, first.1], |b, p| [b[0].min(p.0), b[1].min(p.1), b[2].max(p.0), b[3].max(p.1)]))
    };
    let b = match e {
        Element::Wall(w) => Some(of_wall(w)),
        Element::Door(o) | Element::Window(o) => m.wall(o.host).map(of_wall),
        Element::Floor(f) => of_ring(&f.boundary),
        Element::Ceiling(c) => of_ring(&c.boundary),
        Element::Roof(r) => of_ring(&r.boundary),
        // A tag stands at its host's anchor and its own offset from it; its lettering past that is [`TAG_REACH`]'s.
        Element::Tag(t) if t.view.is_some_and(|v| m.vertical_view(v)) => None,
        Element::Tag(t) => {
            let points = m.tag_points(t);
            let (&first, rest) = points.split_first()?;
            Some(
                rest.iter().fold([first.0, first.1, first.0, first.1], |b, p| [b[0].min(p.0), b[1].min(p.1), b[2].max(p.0), b[3].max(p.1)]),
            )
        }
        Element::Component(c) => {
            use crate::bounds::Bounds;
            let forms = crate::bounds::primitive(m, id);
            let lines = component_index::model_line_bounds(m, c);
            match (forms, lines) {
                (Bounds::Box([a, b]), Bounds::Box([c, d])) => Some([a[0].min(c[0]), a[1].min(c[1]), b[0].max(d[0]), b[1].max(d[1])]),
                (Bounds::Box([lo, hi]), _) | (_, Bounds::Box([lo, hi])) => Some([lo[0], lo[1], hi[0], hi[1]]),
                _ => None,
            }
        }
        _ if e.column().is_some() || e.run().is_some() => match crate::bounds::primitive(m, id) {
            crate::bounds::Bounds::Box([lo, hi]) => Some([lo[0], lo[1], hi[0], hi[1]]),
            _ => None,
        },
        _ => None,
    };
    b.filter(|b| b.iter().all(|v| v.is_finite()))
}

/// Of `also` and what plan `key` finds among everything rather than by where it is (stairs, ramps, imports, the ground) or by its
/// height (pipes, beams), those that `wanted` takes and whose boxes meet one of `squares` or that have none ([`plan_box`]).
pub(crate) fn near_in_plan(m: &Model, key: Guid, squares: &[[f64; 4]], also: Vec<Id>, wanted: impl Fn(&Element) -> bool) -> Vec<Id> {
    let lookup = m.lookup();
    let level = m.plan_level(key).map_or(key, |l| m.guid(l));
    let r = plan_range_of(m, key, level, false);
    let (lo, hi) = (r.depth.min(r.cut).min(r.top), r.cut.max(r.top).max(r.depth));
    let mut ids: std::collections::BTreeSet<Id> = lookup.other().chain(also).chain(lookup.rare("framingsystem")).collect();
    for (group, one) in lookup.groups() {
        if let (crate::derived::Group::Run { .. }, Some(e)) = (group, m.elements.get(one)) {
            // As `plan_candidates` grows them by their section.
            let grow = m.run_type(e).map_or(f64::NAN, |t| 2.0 * m.run_type_reach(t) + 2.0);
            ids.extend(lookup.group_between(group, lo - grow, hi + grow));
        }
    }
    let meets = |x: [f64; 4]| squares.iter().any(|b| x[0] <= b[2] && b[0] <= x[2] && x[1] <= b[3] && b[1] <= x[3]);
    ids.into_iter().filter(|id| m.elements.get(*id).is_some_and(|e| wanted(e) && plan_box(m, *id, e).is_none_or(meets))).collect()
}

/// The reflected ceiling plan of `level` fitted into `width` x `height` px.
pub fn ceiling_plan(m: &Model, level: impl Key, width: u32, height: u32) -> Drawing {
    let level = m.guid(level);
    let view = plan_fit(m, level, width, height, true);
    draw_plan(m, level, view, true, annotation(m, level, view), scale_of(m, level), true)
}

/// The reflected ceiling plan of `level` as `view` shows it: cut [`CEILING_CUT`] above the level
/// (over the doors) and looking up, at the ceilings up to the level above, as a floor plan lies
/// (not mirrored). Its grids and its sections' marks; no annotation of the floor plan's.
pub fn draw_ceiling(m: &Model, level: impl Key, view: View) -> Drawing {
    draw_plan(m, level, view, true, annotation(m, level, view), scale_of(m, level), false)
}

/// How big the annotation of view `id` is drawn through `view`, times the size it is laid out at. A view with a scale
/// holds it as paper at that scale would: its lettering and marks a fixed size on paper, which `scale` mm of the model per
/// mm of paper and `view` showing `view.scale` pixels to the mm make of it ([`sheet::DENSITY`] pixels to a mm of paper); on
/// a sheet, where the viewport sets the scale, it is 1. A view with no scale of its own is at the units' default
/// ([`crate::units::Units::default_scale`]). It is the pens' own factor ([`paper_of`]) at any zoom: held to a tenth and ten
/// times, as it was, lettering, marks and what a tag's family draws came apart from the model and their own lines past that.
pub fn annotation(m: &Model, id: impl Key, view: View) -> f32 {
    annotation_of(scale_of(m, id), view.scale)
}

/// [`annotation`] for a view at scale 1 : `n` shown at `scale` pixels to the mm.
fn annotation_of(n: f64, scale: f64) -> f32 {
    // Never 0: what is laid out in paper's pixels is divided by it.
    paper_of(n, scale).max(1e-6)
}

/// An area's name and what it covers, as an area plan writes them: how far below its place each is, and how tall, in px.
pub(crate) const AREA_LABEL: [(f32, f32); 2] = [(-9.0, 13.0), (9.0, 12.0)];

/// A dash, 2 mm on and 1 mm off on the paper.
pub(crate) const DASHED: [f32; 2] = [10.0, 5.0];
/// A drip line's: dots a little apart, as its emitters are.
const DRIPS: [f32; 2] = [2.0, 4.0];

/// `pattern`'s on and off lengths, pixels of a sheet's drawing, at `k` times them: none, so a solid line, where a repeat would be
/// under two pixels or isn't a number, as a line pattern's is.
pub(crate) fn on_paper(pattern: &[f32], k: f32) -> Option<Vec<f32>> {
    let dash: Vec<f32> = pattern.iter().map(|x| x * k).collect();
    let repeat: f32 = dash.iter().sum();
    (repeat.is_finite() && repeat >= 2.0 && dash.iter().all(|x| *x >= 0.0)).then_some(dash)
}

/// How many times [`sheet::DENSITY`] pixels a mm of the paper a view at 1 : `n` stands for is, at `scale` pixels to the mm: what
/// sizes the pens. For a hostile scale or zoom, 0 (a hairline) when it isn't a number and no more than a million.
fn paper_of(n: f64, scale: f64) -> f32 {
    let k = n * scale / sheet::DENSITY;
    if k.is_finite() && k > 0.0 { k.min(1e6) as f32 } else { 0.0 }
}

/// The level of detail view `id` draws at: its own, or its template's where that controls it.
fn detail_of(m: &Model, id: impl Key) -> Detail {
    crate::graphics::graphics_of(m, id).map_or_else(Detail::default, |g| g.resolved(m).detail)
}

/// Plan `level` as `draw` draws it, its annotation `k` times the size it is laid out at: a sheet's, at paper size.
pub fn draw_at(m: &Model, level: impl Key, view: View, k: f32) -> Drawing {
    let key = m.guid(level);
    draw_plan(m, key, view, revision_clouds::is_ceiling(m, key), k, f64::from(k) * sheet::DENSITY / view.scale, false)
}

/// What detail view `id` shows of its parent: its region. A reference callout has no drawing of its own: its mark opens the
/// view it refers to.
pub(crate) fn detail_extent(m: &Model, id: impl Key) -> Option<[P2; 2]> {
    match m.elements.get(id)? {
        Element::DetailView(v) => v.target.is_none().then_some(v.region),
        _ => None,
    }
}

/// Detail view `id` fitted into `width` x `height` px: a fragment of a plan, cropped to its region, or of a section or an
/// elevation, from its region along the parent line and its heights.
pub fn detail_fit(m: &Model, id: impl Key, width: u32, height: u32) -> View {
    if m.plan_level(id).is_some() {
        let mut pts: Vec<P2> = detail_extent(m, id).map(|[lo, hi]| vec![lo, hi]).unwrap_or_else(|| plan_extent(m, id));
        pts.extend(annotation_area(m, id).into_iter().flat_map(|c| c.corners()));
        fit(&pts, width, height, scale_of(m, id))
    } else {
        section_fit(m, id, width, height)
    }
}

/// Detail view `id` through `view`: a fragment of a plan at the view's crop, annotated in the parent's coordinates, or the
/// section or elevation it is a fragment of.
pub fn detail(m: &Model, id: impl Key, view: View) -> Drawing {
    if m.plan_level(id).is_some() {
        draw_plan(m, id, view, false, annotation(m, id, view), scale_of(m, id), true)
    } else {
        section(m, id, view)
    }
}

/// Detail view `id` as a sheet draws it, its annotation `k` times the size it is laid out at.
pub fn detail_at(m: &Model, id: impl Key, view: View, k: f32) -> Drawing {
    if m.plan_level(id).is_some() {
        draw_plan(m, id, view, false, k, f64::from(k) * sheet::DENSITY / view.scale, false)
    } else {
        section_at(m, id, view, k)
    }
}

/// What drafting view `id` shows, mm in its own coordinates: its crop, or everything drawn with a metre round it; none for
/// another view.
pub fn drafting_extent(m: &Model, id: impl Key) -> Option<[P2; 2]> {
    let Element::DraftingView(v) = m.elements.get(id)? else { return None };
    if let Some(crop) = v.crop {
        return Some(crop);
    }
    let guid = m.guid(id);
    let mut lo = P2(f64::INFINITY, f64::INFINITY);
    let mut hi = P2(f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut any = false;
    for e in m.lookup().referrers(&guid).filter_map(|e| m.elements.get(e)) {
        let pts: Vec<P2> = match e {
            Element::DetailLine(l) if m.same(l.view, id) => l.curve.points(),
            Element::FilledRegion(r) if m.same(r.view, id) => r.sketch.iter().flat_map(|c| c.points()).collect(),
            Element::Text(n) if m.same(n.view, id) => std::iter::once(n.at).chain(n.leader_points()).collect(),
            Element::Annotation(a) if m.same(a.view, id) => std::iter::once(a.at).chain(annotation_corners(m, a)).collect(),
            Element::Table(t) if m.same(t.view, id) => {
                let (w, h) = table::size(m, t);
                let n = v.scale;
                vec![t.at, P2(t.at.0 + w * n, t.at.1 - h * n)]
            }
            Element::GraphicLegend(g) if m.same(g.view, id) => {
                table::graphic_legend_bounds(m, g).map_or_else(Vec::new, |[lo, hi]| vec![lo, hi])
            }
            Element::Dimension(d) if d.view.is_some_and(|v| m.same(v, id)) => vec![d.at],
            Element::RepeatingDetail(r) if m.same(r.view, id) => repeat_reach(m, r),
            Element::DetailGroup(g) if m.same(g.view, id) => vec![g.at],
            Element::Image(im) if im.view.is_some_and(|v| m.same(v, id)) => im.corners(m).map_or(vec![im.at], Vec::from),
            _ => continue,
        };
        for p in pts {
            lo = P2(lo.0.min(p.0), lo.1.min(p.1));
            hi = P2(hi.0.max(p.0), hi.1.max(p.1));
            any = true;
        }
    }
    // An empty view keeps a ten-metre sheet round its origin, so there is somewhere to draw.
    Some(if any { [lo - P2(1000.0, 1000.0), hi + P2(1000.0, 1000.0)] } else { [P2(-5000.0, -5000.0), P2(5000.0, 5000.0)] })
}

/// Drafting view `id` fitted into `width` x `height` px, at its scale.
pub fn drafting_fit(m: &Model, id: impl Key, width: u32, height: u32) -> View {
    match drafting_extent(m, id) {
        Some([lo, hi]) => fit(&[lo, hi], width, height, scale_of(m, id)),
        None => fit(&[], width, height, scale_of(m, id)),
    }
}

/// Drafting view `id` through `view`, in its own coordinates. It shows no model: all it draws is annotation, in the annotation's
/// pens. `k` is its annotation's size as it is laid out: [`annotation`] in an open view, 1.0 at paper size on a sheet.
pub fn drafting_at(m: &Model, id: impl Key, view: View, k: f32) -> Drawing {
    let n = f64::from(k) * sheet::DENSITY / view.scale;
    let mut d = Drawing::new(view);
    (d.k, d.paper, d.detail, d.weights) = (k, paper_of(n, view.scale), Detail::Fine, m.line_weights().at(n));
    let Some(own_view) = m.elements.id(id) else { return d };
    let look = Look::of(m, own_view);
    d.pattern_styles = look.pattern_styles();
    let own: Vec<(Id, &Element)> =
        m.lookup().referrers(&m.guid(own_view)).filter(|e| look.shows(*e)).filter_map(|e| Some((e, m.elements.get(e)?))).collect();
    // The pictures at the back, under all else.
    let pictures = |d: &mut Drawing, front: bool| {
        for &(nid, e) in &own {
            if let Element::Image(im) = e
                && im.front == front
                && im.view.is_some_and(|v| m.same(v, own_view))
            {
                d.owner = Some(nid);
                image(d, m, im);
            }
        }
    };
    pictures(&mut d, false);
    // Its regions over the paper, under the lines; or, in a view whose detail elements were arranged (`draw_order.rs`), all of
    // those, bottom first.
    let arranged = crate::draw_order::arranged(m, own.iter().copied());
    let stack: Vec<(Id, &Element)> = if arranged {
        crate::draw_order::sort(m, own.iter().copied())
            .into_iter()
            .flat_map(|(id, e)| crate::draw_order::drawn(m, id, e))
            .filter(|(id, _)| look.shows(*id))
            .collect()
    } else {
        Vec::new()
    };
    let letters = |t: Id| look.shows(t);
    for &(nid, e) in if arranged { &stack } else { &own } {
        d.owner = Some(nid);
        match e {
            Element::FilledRegion(r) if m.same(r.view, own_view) => filled_region(&mut d, m, r),
            Element::DetailLine(l) if arranged && m.same(l.view, own_view) => detail_line(&mut d, m, l),
            Element::RepeatingDetail(r) if arranged && m.same(r.view, own_view) => detail_members(&mut d, m, &r.members(m), false),
            Element::Annotation(a) if arranged && m.same(a.view, own_view) => annotation_symbol(&mut d, m, a, false),
            _ => {}
        }
    }
    let mut rooms = None;
    for &(nid, e) in &own {
        if arranged && crate::draw_order::stacked(m, e).is_some() {
            cloud_tags(&mut d, m, nid, letters);
            continue;
        }
        d.owner = Some(nid);
        match e {
            Element::Text(n) if m.same(n.view, own_view) && opaque_note(m, e).is_none() => note(&mut d, m, n),
            Element::Annotation(a) if m.same(a.view, own_view) => annotation_symbol(&mut d, m, a, false),
            Element::Table(t) if m.same(t.view, own_view) => table::draw(&mut d, m, t),
            Element::GraphicLegend(g) if m.same(g.view, own_view) => table::draw_graphic_legend(&mut d, m, g),
            Element::Dimension(dm) if dm.view.is_some_and(|v| m.same(v, own_view)) => dimension(&mut d, m, dm),
            Element::DetailLine(l) if m.same(l.view, own_view) => {
                detail_line(&mut d, m, l);
                cloud_tags(&mut d, m, nid, letters);
            }
            Element::RepeatingDetail(r) if m.same(r.view, own_view) => detail_members(&mut d, m, &r.members(m), false),
            // A keynote of a place in it.
            Element::Tag(t) if t.note.is_some() && m.tag_view(t).is_some_and(|v| m.same(v, own_view)) => {
                if let Some(anchor) = m.tag_anchor(t) {
                    let rooms = rooms.get_or_insert_with(|| crate::rooms::Rooms::new(m));
                    tag_at(&mut d, m, t, rooms, (anchor, tag_turn(m, t, 0.0)), false);
                }
            }
            _ => {}
        }
    }
    for &(nid, e) in &own {
        if let Some(n) = opaque_note(m, e)
            && m.same(n.view, own_view)
        {
            d.owner = Some(nid);
            note(&mut d, m, n);
        }
    }
    // And the pictures brought to the front, over it.
    pictures(&mut d, true);
    d.owner = None;
    d.by_category(&m.line_patterns, |o, sub| style_of(m, o, sub));
    look.dress(&mut d);
    d.weigh(|_| true);
    d
}

/// [`drafting_at`] in an open view, its annotation at its own scale.
pub fn drafting(m: &Model, id: impl Key, view: View) -> Drawing {
    drafting_at(m, id, view, annotation(m, id, view))
}

/// How much finer a plan reads a scan's index where its cut plane cuts it, within [`crate::snap::CUT_BAND`], than elsewhere.
const BAND: f64 = 3.0;

/// The most points of scans' indexes a picture `w` by `h` px draws: half a point a pixel, between [`crate::cloud::lod::DRAWN`]
/// and four times it, so a sheet exported at a high resolution reads what it shows, and a small picture doesn't read less than
/// a screen's.
fn output_points(w: usize, h: usize) -> usize {
    let most = crate::cloud::lod::DRAWN;
    (w.saturating_mul(h) / 2).clamp(most, 4 * most)
}

/// The points of the scans' indexes a section's or an elevation's picture from `cam` reads, as a plan's are read: from the cache
/// only where [`from_cache`] says, counting what it didn't have.
pub(crate) fn scan_detail_for(m: &Model, cam: &view3d::Camera, look: &Look) -> view3d::Detail {
    if m.clouds.values().all(|c| c.indexed().is_none()) {
        return view3d::Detail::default();
    }
    let load = FROM_CACHE.with(|c| !c.get());
    let most = output_points(cam.width as usize, cam.height as usize);
    let detail = view3d::scan_detail(m, cam, look, most, load);
    MISSING.with(|n| n.set(n.get() + detail.missing));
    detail
}

thread_local! {
    /// Whether plans drawn on this thread take only the nodes of scans' indexes read already ([`from_cache`]).
    static FROM_CACHE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The nodes they would have drawn that weren't read.
    static MISSING: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// What `f` draws, its plans taking of the scans' indexes only the nodes read already, and how many they'd have read: what a
/// window draws at once, reading the rest on a thread of its own and drawing again. Elsewhere a plan reads what it shows.
pub fn from_cache<T>(f: impl FnOnce() -> T) -> (T, usize) {
    let before = FROM_CACHE.with(|c| c.replace(true));
    let missing = MISSING.with(|m| m.replace(0));
    let out = f();
    FROM_CACHE.with(|c| c.set(before));
    (out, MISSING.with(|m| m.replace(missing)))
}

/// The points of the scans a plan sees, from its cut plane down to its view depth, as Revit draws a point cloud in plan: from
/// above, each a dot [`view3d::DOT`] pixels wide in its colour (or the view's), the highest at each pixel on top, no more than
/// [`view3d::DRAWN`] of them among the scans. Each scan is one picture, no bigger than its dots and clear where it has none, so
/// it picks where its points are.
fn scans(d: &mut Drawing, m: &Model, range: &PlanRange, look: &Look) {
    let placed: Vec<(Id, &crate::model::PointCloud, &crate::cloud::Cloud)> = m
        .rare("pointcloud")
        .into_iter()
        .filter_map(|id| Some((id, m.elements.get(id)?)))
        .filter_map(|(id, e)| match e {
            Element::PointCloud(pc) if pc.visible && look.shows(id) => Some((id, pc, m.clouds.get(&pc.cloud)?)),
            _ => None,
        })
        .collect();
    let step = view3d::every(placed.iter().map(|(_, _, c)| c.len()).sum());
    let (w, h) = (i64::from(d.view.width), i64::from(d.view.height));
    let (dot, half) = (view3d::DOT as i64, view3d::DOT as f64 / 2.0);
    let grey = Rgb(crate::cloud::GREY, crate::cloud::GREY, crate::cloud::GREY);
    // The nodes of the scans' indexes the plan reads below the top the project holds: each in the slab and the picture, down
    // to where its points are closer than a dot or two, one budget for all the scans, the most needed first.
    let mut chosen: Vec<Vec<std::sync::Arc<crate::cloud::lod::Points>>> = vec![Vec::new(); placed.len()];
    {
        let view = d.view;
        let indexed: Vec<(usize, &std::sync::Arc<crate::cloud::lod::Indexed>)> =
            placed.iter().enumerate().filter_map(|(k, (_, _, c))| c.indexed().map(|ix| (k, ix))).collect();
        let seens: Vec<Box<crate::cloud::lod::Seen<'static>>> = indexed
            .iter()
            .map(|&(k, _)| {
                let place = m.cloud_place(placed[k].1);
                let (depth, cut) = (range.depth, range.cut);
                Box::new(move |lo: [f64; 3], hi: [f64; 3]| -> Option<f64> {
                    let (mut x0, mut y0, mut z0, mut x1, mut y1, mut z1) =
                        (f64::INFINITY, f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
                    for c in 0..8 {
                        let [x, y, z] = place(std::array::from_fn(|a| (if c >> a & 1 == 0 { lo[a] } else { hi[a] }) as f32));
                        let (px, py) = view.px(P2(x, y));
                        (x0, y0, x1, y1) = (x0.min(f64::from(px)), y0.min(f64::from(py)), x1.max(f64::from(px)), y1.max(f64::from(py)));
                        (z0, z1) = (z0.min(z), z1.max(z));
                    }
                    let shows = z1 >= depth - TOL && z0 <= cut && x1 >= 0.0 && y1 >= 0.0 && x0 <= w as f64 && y0 <= h as f64;
                    // Where the cut cuts what was measured, what's traced, read finer: a third of the spacing elsewhere.
                    let band = z1 >= cut - crate::snap::CUT_BAND && z0 <= cut;
                    shows.then_some(if band { view.scale * BAND } else { view.scale })
                }) as Box<crate::cloud::lod::Seen<'static>>
            })
            .collect();
        let asked: Vec<(&crate::cloud::lod::Indexed, &crate::cloud::lod::Seen<'_>)> =
            indexed.iter().zip(&seens).map(|((_, ix), seen)| (ix.as_ref(), seen.as_ref())).collect();
        let load = FROM_CACHE.with(|c| !c.get());
        for (s, i) in crate::cloud::lod::select(&asked, output_points(w as usize, h as usize)) {
            let Some(&(k, ix)) = indexed.get(s) else { continue };
            match if load { ix.fetch(i) } else { ix.cached(i) } {
                Some(p) => chosen[k].push(p),
                None if !ix.settled(i) => MISSING.with(|m| m.set(m.get() + 1)),
                None => {}
            }
        }
    }
    for (k, (id, pc, cloud)) in placed.into_iter().enumerate() {
        let place = m.cloud_place(pc);
        let colours = cloud.colours();
        let stretch = cloud.intensity_levels();
        let paint = look.scan_colour(id);
        // The heights a ramp runs between: those the view gives, or the scan's own foot and head in the model.
        let (low, high) = match (paint.low, paint.high, m.cloud_box(id)) {
            (Some(lo), Some(hi), _) => (lo, hi),
            (lo, hi, Some((foot, head))) => (lo.unwrap_or(foot[2]), hi.unwrap_or(head[2])),
            (lo, hi, None) => (lo.unwrap_or(0.0), hi.unwrap_or(0.0)),
        };
        let nodes = &chosen[k];
        let pieces = std::iter::once((cloud.points(), colours, cloud.intensity(), step)).chain(
            nodes
                .iter()
                .map(|n| (n.points.as_slice(), n.colours.as_deref().map(Vec::as_slice), n.intensity.as_deref().map(Vec::as_slice), 1)),
        );
        // Each point it sees: its dot's corner, px, its height and its colour.
        let mut seen: Vec<(i64, i64, f64, Rgb)> = Vec::new();
        for (points, colours, intensity, step) in pieces {
            for (i, p) in points.iter().enumerate().step_by(step) {
                let [x, y, z] = place(*p);
                if !(range.depth - TOL..=range.cut).contains(&z) {
                    continue;
                }
                let (px, py) = d.view.px(P2(x, y));
                let (x0, y0) = ((f64::from(px) - half).round(), (f64::from(py) - half).round());
                if !(x0 > -(dot as f64) && y0 > -(dot as f64) && x0 < w as f64 && y0 < h as f64) {
                    continue;
                }
                let own = || colours.and_then(|c| c.get(i)).map_or(grey, |c| Rgb(c[0], c[1], c[2]));
                let base = match paint.by {
                    crate::graphics::ScanBy::Elevation if high > low => crate::graphics::ramp((z - low) / (high - low)),
                    crate::graphics::ScanBy::Elevation => crate::graphics::ramp(0.5),
                    crate::graphics::ScanBy::Intensity => {
                        intensity.and_then(|l| l.get(i)).map_or_else(own, |&v| crate::graphics::intensity_colour(v, &stretch))
                    }
                    crate::graphics::ScanBy::Normal => own(),
                };
                seen.push((x0 as i64, y0 as i64, z, look.surface(id, base)));
            }
        }
        let Some((lo, hi)) = seen.iter().fold(None, |b: Option<((i64, i64), (i64, i64))>, &(x, y, ..)| {
            let ((x0, y0), (x1, y1)) = b.unwrap_or(((x, y), (x, y)));
            Some(((x0.min(x), y0.min(y)), (x1.max(x), y1.max(y))))
        }) else {
            continue;
        };
        let (lo, hi) = ((lo.0.max(0), lo.1.max(0)), ((hi.0 + dot).min(w), (hi.1 + dot).min(h)));
        let (pw, ph) = ((hi.0 - lo.0).max(0) as usize, (hi.1 - lo.1).max(0) as usize);
        let mut top = vec![f64::NEG_INFINITY; pw * ph];
        let mut rgba = vec![0; pw * ph * 4];
        for (x0, y0, z, c) in seen {
            for py in y0.max(lo.1)..(y0 + dot).min(hi.1) {
                for px in x0.max(lo.0)..(x0 + dot).min(hi.0) {
                    let k = (py - lo.1) as usize * pw + (px - lo.0) as usize;
                    if let (Some(t), Some(out)) = (top.get_mut(k), rgba.get_mut(4 * k..4 * k + 4))
                        && z > *t
                    {
                        *t = z;
                        out.copy_from_slice(&[c.0, c.1, c.2, 255]);
                    }
                }
            }
        }
        d.own(Some(id));
        d.push(Prim::Image {
            at: (lo.0 as f32, lo.1 as f32),
            width: pw as u32,
            height: ph as u32,
            rgba,
            ink: look.filled(id),
            angle: 0.0,
            full: None,
        });
    }
    d.own(None);
}

/// The images a plan shows, under its CAD drawings and the model, or with `front` those drawn over the model: those placed on
/// its level, in each of its plans or in this one only. A PDF's page the project holds as a drawing is drawn as its lines,
/// fills and pictures; any other image is its picture's pixels, the nearest to each of the view's. Each stands upright
/// whatever way the view is turned, mirrored as it says.
fn images(d: &mut Drawing, m: &Model, key: crate::ids::Guid, level: crate::ids::Guid, look: &Look, front: bool) {
    for (id, e) in m.rare("image").into_iter().filter_map(|id| Some((id, m.elements.get(id)?))) {
        let Element::Image(im) = e else { continue };
        if im.front != front || im.level != Some(level) || im.view.is_some_and(|v| v != key) || !look.shows(id) {
            continue;
        }
        d.own(Some(id));
        image(d, m, im);
    }
    d.own(None);
}

/// Image `im`, where it stands in the view `d` draws: a plan, or a sheet's paper.
pub(crate) fn image(d: &mut Drawing, m: &Model, im: &crate::model::PlacedImage) {
    let Some(h) = im.height(m) else { return };
    let part = std::mem::replace(&mut d.part, Part::Picture);
    match m.pdfs.get(&im.picture) {
        Some(doc) if !doc.drawing().items.is_empty() && im.angle == 0.0 && im.crop.is_none() => pdf_page(d, im, h, doc.drawing()),
        Some(doc) if !doc.drawing().items.is_empty() => pdf_page_turned(d, im, h, doc.drawing()),
        _ => picture_image(d, m, im, h),
    }
    d.part = part;
}

/// Where a point of a placed image is in the view, px, from where it is across and down its picture, 0 to 1.
fn image_px(view: View, im: &crate::model::PlacedImage, h: f64) -> impl Fn(f64, f64) -> (f32, f32) + use<'_> {
    let (left, top, w) = (im.at.0 - im.width / 2.0, im.at.1 + h / 2.0, im.width);
    move |u: f64, v: f64| {
        let (u, v) = im.shown_at((u, v));
        view.px(P2(left + u * w, top - v * h))
    }
}

/// A placed image's picture: the part of it in the view, in whole pixels, which the drawing doesn't work out: a window draws the
/// picture itself, however the view zooms.
fn picture_image(d: &mut Drawing, m: &Model, im: &crate::model::PlacedImage, h: f64) {
    let Some(picture) = m.images.get(&im.picture) else { return };
    let (vw, vh) = (f64::from(d.view.width), f64::from(d.view.height));
    let (cx, cy) = d.view.px(im.at);
    let (w_px, h_px) = (im.width * d.view.scale, h * d.view.scale);
    let (x0, y0) = (f64::from(cx) - w_px / 2.0, f64::from(cy) - h_px / 2.0);
    // Clockwise on the pixels, whose y is down. The view as the picture lies before it is turned: the box round it.
    let turn = -im.angle.to_radians();
    let [vx0, vy0, vx1, vy1] = if im.angle == 0.0 { [0.0, 0.0, vw, vh] } else { turned_box((cx, cy), -turn, (vw, vh)) };
    let (a, b, c, dd) = (x0.max(vx0), y0.max(vy0), (x0 + w_px).min(vx1), (y0 + h_px).min(vy1));
    // Whole pixels; none of what a crop cuts off.
    let (a, b, c, dd) = match im.crop {
        None => (a.floor(), b.floor(), c.ceil(), dd.ceil()),
        Some(_) => (a.ceil(), b.ceil(), c.floor(), dd.floor()),
    };
    if !(c > a && dd > b) {
        return;
    }
    let ((l, t), (r, bottom)) = (im.picture_at(((a - x0) / w_px, (b - y0) / h_px)), im.picture_at(((c - x0) / w_px, (dd - y0) / h_px)));
    let full = Full { picture: picture.clone(), part: [l, t, r, bottom], grey: false, cut: None };
    let prim = Prim::Image {
        at: (a as f32, b as f32),
        width: (c - a) as u32,
        height: (dd - b) as u32,
        rgba: Vec::new(),
        ink: false,
        angle: 0.0,
        full: Some(full),
    };
    if im.angle == 0.0 {
        d.push(prim);
        return;
    }
    // Turned, it reaches past the view, which on a sheet is a frame among others: cut there.
    for prim in prim.rotated((cx, cy), turn as f32).cropped((0.0, 0.0), (vw as f32, vh as f32)) {
        d.push(prim);
    }
}

/// The box round a view `w` by `h` px turned `angle` radians about `about`: its left, top, right and bottom.
fn turned_box(about: (f32, f32), angle: f64, (w, h): (f64, f64)) -> [f64; 4] {
    let (sin, cos) = angle.sin_cos();
    let mut out = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for (x, y) in [(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)] {
        let (dx, dy) = (x - f64::from(about.0), y - f64::from(about.1));
        let (x, y) = (f64::from(about.0) + dx * cos - dy * sin, f64::from(about.1) + dx * sin + dy * cos);
        out = [out[0].min(x), out[1].min(y), out[2].max(x), out[3].max(y)];
    }
    out
}

/// A PDF's page turned or cropped: drawn square, as [`pdf_page`] does, in a view that covers this one whichever way it is turned,
/// cut to what its crop leaves, then turned.
fn pdf_page_turned(d: &mut Drawing, im: &crate::model::PlacedImage, h: f64, page: &crate::pdf_in::Drawing) {
    let (vw, vh) = (f64::from(d.view.width), f64::from(d.view.height));
    let side = vw.hypot(vh).ceil() as u32;
    let (sin, cos) = im.angle.to_radians().sin_cos();
    let from = P2(d.view.cx, d.view.cy) - im.at;
    let middle = im.at + P2(from.0 * cos + from.1 * sin, -from.0 * sin + from.1 * cos);
    let square = View { angle: 0.0, cx: middle.0, cy: middle.1, width: side, height: side, ..d.view };
    let mut on = Drawing::new(square);
    pdf_page(&mut on, im, h, page);
    let (lo, hi) = (square.px(im.at + P2(-im.width / 2.0, h / 2.0)), square.px(im.at + P2(im.width / 2.0, -h / 2.0)));
    let (dx, dy) = (((vw - f64::from(side)) / 2.0) as f32, ((vh - f64::from(side)) / 2.0) as f32);
    let (about, turn) = (((vw / 2.0) as f32, (vh / 2.0) as f32), -(im.angle + d.view.angle).to_radians() as f32);
    for prim in on.prims {
        let left = if im.crop.is_some() { prim.cropped(lo, hi) } else { vec![prim] };
        for prim in left {
            let prim = prim.moved(dx, dy);
            let prim = if turn == 0.0 { prim } else { prim.rotated(about, turn) };
            for prim in prim.cropped((0.0, 0.0), (vw as f32, vh as f32)) {
                d.push(prim);
            }
        }
    }
}

/// A PDF's page placed: its fills, its lines (as wide as they print, scaled with the page, a pixel at least) and the pictures
/// in it, each left out where it lies outside the view.
fn pdf_page(d: &mut Drawing, im: &crate::model::PlacedImage, h: f64, page: &crate::pdf_in::Drawing) {
    use crate::pdf_in::Item;
    let [pw, ph] = page.size;
    if pw <= 0.0 || ph <= 0.0 {
        return;
    }
    let px = image_px(d.view, im, h);
    let at = |p: &[f32; 2]| px(f64::from(p[0]) / pw, f64::from(p[1]) / ph);
    // Pixels for each of the page's points.
    let k = (im.whole_width() * d.view.scale / pw) as f32;
    let (vw, vh) = (d.view.width as f32, d.view.height as f32);
    let seen = |b: [f32; 4]| {
        let (p, q) = (at(&[b[0], b[1]]), at(&[b[2], b[3]]));
        let (x0, x1, y0, y1) = (p.0.min(q.0), p.0.max(q.0), p.1.min(q.1), p.1.max(q.1));
        x1 >= 0.0 && x0 <= vw && y1 >= 0.0 && y0 <= vh && (x1 - x0 >= 0.25 || y1 - y0 >= 0.25)
    };
    // Over white where it lets the paper through.
    let rgb = |c: [u8; 4]| {
        let a = u16::from(c[3]);
        let over = |v: u8| ((u16::from(v) * a + 255 * (255 - a)) / 255) as u8;
        Rgb(over(c[0]), over(c[1]), over(c[2]))
    };
    for item in &page.items {
        if !seen(item.bounds()) {
            continue;
        }
        match item {
            Item::Fill { rings, rgba, .. } => {
                let rings: Vec<Vec<(f32, f32)>> = rings.iter().map(|r| r.iter().map(at).collect()).collect();
                d.push(Prim::Fill { rings, color: rgb(*rgba) });
            }
            Item::Stroke { lines, rgba, width, dash, .. } => {
                let width = (width * k).max(1.0);
                let dash = dash.as_ref().map(|ds| ds.iter().map(|x| (x * k).max(0.5)).collect::<Vec<f32>>());
                for (pts, closed) in lines {
                    let pts: Vec<(f32, f32)> = pts.iter().map(at).collect();
                    d.push(Prim::Line { pts, width, color: rgb(*rgba), dash: dash.clone(), closed: *closed });
                }
            }
            Item::Image { w, h: ih, rgba, m: mm, local, .. } => pdf_picture(d, &at, *w, *ih, rgba, mm, *local),
        }
    }
}

/// A picture inside a PDF's page, at `mm` (its pixels' space to the page's points), drawn into the view by `at`, the view's
/// pixel nearest each of its own.
fn pdf_picture(d: &mut Drawing, at: &dyn Fn(&[f32; 2]) -> (f32, f32), w: u32, h: u32, rgba: &[u8], mm: &[f64; 6], local: [f64; 2]) {
    // Its corners in the view, and the way back from the view to its pixels.
    let page = |x: f64, y: f64| [(mm[0] * x + mm[2] * y + mm[4]) as f32, (mm[1] * x + mm[3] * y + mm[5]) as f32];
    let o = at(&page(0.0, 0.0));
    let ex = at(&page(local[0], 0.0));
    let ey = at(&page(0.0, local[1]));
    let (ax, ay, bx, by) = (f64::from(ex.0 - o.0), f64::from(ex.1 - o.1), f64::from(ey.0 - o.0), f64::from(ey.1 - o.1));
    let det = ax * by - ay * bx;
    if det.abs() < 1e-9 || w == 0 || h == 0 {
        return;
    }
    let far = (f64::from(ex.0 + ey.0 - o.0), f64::from(ex.1 + ey.1 - o.1));
    let xs = [f64::from(o.0), f64::from(ex.0), f64::from(ey.0), far.0];
    let ys = [f64::from(o.1), f64::from(ex.1), f64::from(ey.1), far.1];
    let (vw, vh) = (f64::from(d.view.width), f64::from(d.view.height));
    let x0 = xs.iter().copied().fold(f64::MAX, f64::min).max(0.0).floor();
    let x1 = xs.iter().copied().fold(f64::MIN, f64::max).min(vw).ceil();
    let y0 = ys.iter().copied().fold(f64::MAX, f64::min).max(0.0).floor();
    let y1 = ys.iter().copied().fold(f64::MIN, f64::max).min(vh).ceil();
    if !(x1 > x0 && y1 > y0) {
        return;
    }
    let (cols, rows) = ((x1 - x0) as usize, (y1 - y0) as usize);
    let mut out = vec![0u8; cols * rows * 4];
    for r in 0..rows {
        for c in 0..cols {
            let (px, py) = (x0 + c as f64 + 0.5 - f64::from(o.0), y0 + r as f64 + 0.5 - f64::from(o.1));
            let s = (px * by - py * bx) / det;
            let t = (ax * py - ay * px) / det;
            if !(0.0..1.0).contains(&s) || !(0.0..1.0).contains(&t) {
                continue;
            }
            let (u, v) = ((s * f64::from(w)) as usize, (t * f64::from(h)) as usize);
            let i = (v * w as usize + u) * 4;
            let Some(p) = rgba.get(i..i + 4) else { continue };
            out[(r * cols + c) * 4..(r * cols + c) * 4 + 4].copy_from_slice(p);
        }
    }
    d.push(Prim::Image {
        at: (x0 as f32, y0 as f32),
        width: cols as u32,
        height: rows as u32,
        rgba: out,
        ink: false,
        angle: 0.0,
        full: None,
    });
}

/// The CAD drawings a plan shows, under all the rest but its scans, as Revit draws an import in the background: those placed on
/// its level, in each of its plans or in this one only, of the layers the import and the view show. Each entity is drawn in its
/// colour (the view's ink where it has none, or the import draws in black), its pen and its linetype; a solid hatch filled, a
/// patterned one as a pale fill of its colour; text lettered at its height, turned and aligned as the drawing has it.
fn cad_imports(d: &mut Drawing, m: &Model, key: crate::ids::Guid, level: crate::ids::Guid, look: &Look) {
    use crate::dxf::{Horizontal, Shape, Vertical};
    // The view in model mm, to leave out what lies outside it.
    let (w, h) = (d.view.width as f32, d.view.height as f32);
    let view = [d.view.mm((0.0, 0.0)), d.view.mm((w, 0.0)), d.view.mm((w, h)), d.view.mm((0.0, h))];
    for (id, e) in m.rare("cadimport").into_iter().filter_map(|id| Some((id, m.elements.get(id)?))) {
        let Element::CadImport(ci) = e else { continue };
        if ci.level != level || ci.view.is_some_and(|v| v != key) || !look.shows(id) {
            continue;
        }
        let Some(cad) = m.cads.get(&ci.cad) else { continue };
        let place = crate::model::cad_place(ci);
        let Some([lo, hi]) = crate::dxf::union(view.map(|q| {
            let p = crate::model::cad_unplace(ci, q);
            [p, p]
        })) else {
            continue;
        };
        let seen = |b: [P2; 2]| b[0].0 <= hi.0 && b[1].0 >= lo.0 && b[0].1 <= hi.1 && b[1].1 >= lo.1;
        // Pixels to each of the drawing's units.
        let k = ci.scale * d.view.scale;
        let in_view = look.hidden_layers(&ci.cad);
        d.own(Some(id));
        for ent in &cad.dxf().entities {
            if !cad.shows(ent, &ci.hidden) || in_view.is_some_and(|l| l.contains(&ent.layer)) || !seen(ent.shape.bounds()) {
                continue;
            }
            let color = cad.color(ent, ci.colors).unwrap_or(INK);
            match &ent.shape {
                Shape::Text { at, height, angle, text, align, .. } => {
                    let px = (height * k) as f32;
                    if px < 1.0 {
                        continue;
                    }
                    let wide = f64::from(font::width(text, px)) / k;
                    let (u, v) =
                        (P2(angle.to_radians().cos(), angle.to_radians().sin()), P2(-angle.to_radians().sin(), angle.to_radians().cos()));
                    let left = match align.h {
                        Horizontal::Left => *at,
                        Horizontal::Center => *at - u * (wide / 2.0),
                        Horizontal::Right => *at - u * wide,
                    };
                    let base = match align.v {
                        Vertical::Baseline | Vertical::Bottom => left,
                        Vertical::Middle => left - v * (height / 2.0),
                        Vertical::Top => left - v * *height,
                    };
                    let middle = d.view.px(place(base + u * (wide / 2.0) + v * (height / 2.0)));
                    d.text_turned(text, middle, px, -((angle + ci.angle + d.view.angle).to_radians()) as f32, color);
                }
                Shape::Point(_) => {}
                Shape::Fill { rings, solid } => {
                    let rings: Vec<Vec<P2>> = rings.iter().map(|r| r.iter().map(|p| place(*p)).collect()).collect();
                    let fill = if *solid { color } else { Rgb(pale(color.0), pale(color.1), pale(color.2)) };
                    d.fill(&rings, fill);
                }
                shape => {
                    let dash = cad.dash(ent).map(|[a, b]| [(a * k) as f32, (b * k) as f32]).filter(|[a, b]| *a >= 1.0 && *b >= 1.0);
                    for (pts, closed) in crate::cad::paths(shape) {
                        let px = pts.iter().map(|p| d.view.px(place(*p))).collect();
                        d.stroke(px, cad.pen(ent), color, dash.map(|d| d.to_vec()), closed);
                    }
                }
            }
        }
    }
    d.own(None);
}

/// A channel of a colour most of the way to the paper: a patterned hatch's fill.
fn pale(v: u8) -> u8 {
    v + (255 - v) / 4 * 3
}

/// A floor plan of `plan`, or `up`, its reflected ceiling plan; `titled`, with its name lettered at its bottom left (an image of
/// it has it; a window letters it itself over the canvas, and shows it in the view's tab, and a sheet has it under its viewport). Its annotation `k` times the size it
/// is laid out at, its pens the line weights' at 1 : `n`.
fn draw_plan(m: &Model, plan: impl Key, view: View, up: bool, k: f32, n: f64, titled: bool) -> Drawing {
    draw_plan_near(m, plan, view, up, k, n, titled, None)
}

/// [`draw_plan`] of the elements whose boxes in plan meet `near` (mm, `[x0, y0, x1, y1]`) and those of no box; all, none.
#[allow(clippy::too_many_arguments)]
fn draw_plan_near(m: &Model, plan: impl Key, view: View, up: bool, k: f32, n: f64, titled: bool, near: Option<[f64; 4]>) -> Drawing {
    let key = m.guid(plan);
    let d = draw_plan_among(m, key, view, up, k, n, titled, true, near);
    // Its twin, which tests hold it to: every element looked at, the walls joined through an index of every wall.
    #[cfg(test)]
    if !WITHOUT_PLAN_TWIN.with(std::cell::Cell::get) {
        let every = regions::uncounted(|| draw_plan_among(m, key, view, up, k, n, titled, false, near));
        let same = d.prims.len() == every.prims.len()
            && d.owners == every.owners
            && d.parts == every.parts
            && d.prims.iter().zip(&every.prims).all(|(a, b)| a.points() == b.points());
        assert!(same, "a plan drawn among the elements that may show in it isn't the plan drawn among every element");
    }
    d
}

#[cfg(test)]
thread_local! {
    static WITHOUT_PLAN_TWIN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
pub(crate) fn without_plan_twin<T>(draw: impl FnOnce() -> T) -> T {
    WITHOUT_PLAN_TWIN.with(|flag| {
        let was = flag.replace(true);
        let drawn = std::panic::catch_unwind(std::panic::AssertUnwindSafe(draw));
        flag.set(was);
        drawn.unwrap_or_else(|p| std::panic::resume_unwind(p))
    })
}

/// [`draw_plan`] of plan `key`: with `among`, its passes look only at the elements that may show in it
/// ([`plan_elements`]), its walls joined through the model's lookup when it is made; else at every element, through an
/// index of every wall.
#[allow(clippy::too_many_arguments)]
fn draw_plan_among(
    m: &Model,
    key: Guid,
    view: View,
    up: bool,
    k: f32,
    n: f64,
    titled: bool,
    among: bool,
    near: Option<[f64; 4]>,
) -> Drawing {
    let raw = plan_raw(m, key, view, up, k, n, among, near, None);
    plan_finish(m, key, up, titled, raw.d, &raw.underlay)
}

/// The passes of a plan's draw, in the order they draw: a primitive's pass is where a plan drawn again puts it ([`Drawing::stage`]).
pub(crate) mod stage {
    /// Its scans, pictures and CAD drawings, under all the rest: none of them an element a pass draws for.
    pub(crate) const BEHIND: u16 = 1;
    /// The ground's surface: a toposolid's material, and a view's analysis colours of it or of a toposurface, under whatever
    /// stands on the ground.
    pub(crate) const GROUND: u16 = 2;
    /// A floor's solid fills, under the rooms' colours ([`super::Drawing::solid_fills_under`]).
    pub(crate) const FLOOR_SOLID: u16 = 3;
    pub(crate) const ROOM_FILL: u16 = 4;
    pub(crate) const FLOOR: u16 = 5;
    pub(crate) const COMPONENT: u16 = 6;
    pub(crate) const SEEN: u16 = 7;
    pub(crate) const SLANT: u16 = 8;
    pub(crate) const RUN_LINE: u16 = 9;
    pub(crate) const OVERHEAD: u16 = 10;
    pub(crate) const CURTAIN_SEEN: u16 = 11;
    /// The walls' and columns' poché as one: of them all.
    pub(crate) const UNION: u16 = 12;
    pub(crate) const CUT_FILL: u16 = 13;
    pub(crate) const CUT_EDGE: u16 = 14;
    pub(crate) const HOLE: u16 = 15;
    pub(crate) const CURTAIN_CUT: u16 = 16;
    pub(crate) const LAYER: u16 = 17;
    /// The lines between what materials' priorities cut and what it meets, over both.
    pub(crate) const SEAM: u16 = 18;
    /// Framed walls' members, over every wall's layers.
    pub(crate) const MEMBER: u16 = 19;
    /// What fills the opening of a door or window its phase takes down.
    pub(crate) const INFILL: u16 = 20;
    pub(crate) const OPENING: u16 = 21;
    /// What the cut hides of the elements whose hidden lines the view shows, over the cut ([`super::hidden`]).
    pub(crate) const HIDDEN: u16 = 22;
    pub(crate) const PROJECTION: u16 = 23;
    /// Valve boxes' symbols, over the pipes in them, and then their valves'.
    pub(crate) const BOX: u16 = 24;
    pub(crate) const BOXED: u16 = 25;
    pub(crate) const PROPERTY: u16 = 26;
    /// Pictures in front of the model.
    pub(crate) const FRONT: u16 = 27;
    /// The first pass over the model's layer ([`super::Drawing::model_under_regions`]).
    pub(crate) const REGION: u16 = 28;
    /// Site's origins: of no element a pass draws for.
    pub(crate) const ORIGIN: u16 = 29;
    pub(crate) const ANNOTATION: u16 = 30;
    /// Notes with an opaque background, over the annotation they hide ([`super::opaque_note`]).
    pub(crate) const OPAQUE_NOTE: u16 = 31;
}

/// What a plan's draw makes before it is finished ([`plan_finish`]): its primitives, each of its pass and the element that pass
/// drew, and what drawing it again after an edit needs of it (`again.rs`).
pub(crate) struct Raw {
    pub(crate) d: Drawing,
    /// What it draws in its underlay, to be lightened.
    pub(crate) underlay: std::collections::BTreeSet<Id>,
    /// The elements its passes looked at, in order.
    pub(crate) elements: Vec<Id>,
    /// Its walls' and columns' cut outlines, in the order of `elements`.
    pub(crate) outlines: Vec<(Id, Vec<P2>)>,
    /// Their inked edges ([`cut_edges`]): of all, or of those drawn again and those next to them.
    pub(crate) edges: Vec<(Id, Vec<Vec<P2>>)>,
    /// Each room it drew, and the box of its region (none, unbounded or redundant).
    pub(crate) rooms: std::collections::BTreeMap<Id, Option<[f64; 4]>>,
    /// The rooms it filled with their colour.
    pub(crate) coloured: std::collections::BTreeSet<Id>,
    /// Whether it drew what only a whole draw draws as it should: a property line (clear of every room's label), or a note of
    /// lettering it couldn't draw; or a region drawn again whose model layer it couldn't put together.
    pub(crate) whole: bool,
}

/// What a plan drawn again draws again: its elements, those of them it draws again, and what it keeps of the draw before.
pub(crate) struct Redraw<'a, 'b> {
    components: &'b component_index::Candidates,
    pub(crate) elements: Vec<(Id, &'a Element)>,
    pub(crate) only: std::collections::HashSet<Id>,
    /// The cut outlines of the draw before but for those of `only`.
    pub(crate) outlines: Vec<(Id, Vec<P2>)>,
    /// Whether rooms it doesn't draw again have their colour.
    pub(crate) coloured: bool,
    /// Whether its scans, pictures and CAD drawings are drawn again.
    pub(crate) under: bool,
    /// The draw before, whose model layer is put together with what is drawn again before a filled region drawn again keeps its ink.
    pub(crate) base: Option<&'b mut again::Old>,
}

/// [`draw_plan_among`] before it is finished; with `redraw`, of only the elements it says, and the passes of no one element whose
/// elements may have changed.
#[allow(clippy::too_many_arguments)]
pub(crate) fn plan_raw(
    m: &Model,
    key: Guid,
    view: View,
    up: bool,
    k: f32,
    n: f64,
    among: bool,
    near: Option<[f64; 4]>,
    redraw: Option<Redraw<'_, '_>>,
) -> Raw {
    let mut shapes = PlanShapes::new(m, &view);
    plan_raw_with_shapes(m, key, view, up, k, n, among, near, redraw, near, &mut shapes, None, false)
}

/// [`plan_raw`] with the shapes its caller shares with a pass of its own, and, for the Family Editor, the forms it drew kept in `picks`.
#[allow(clippy::too_many_arguments)]
fn plan_raw_with_shapes(
    m: &Model,
    key: Guid,
    view: View,
    up: bool,
    k: f32,
    n: f64,
    among: bool,
    near: Option<[f64; 4]>,
    redraw: Option<Redraw<'_, '_>>,
    component_window: Option<[f64; 4]>,
    shapes: &mut PlanShapes<'_>,
    mut picks: Option<&mut DisplayedForms>,
    model_only: bool,
) -> Raw {
    // The plan's own guid says what it is: its graphics, range, crop and annotation; its level is what it shows of the model.
    let level = m.plan_level(key).map_or(key, |l| m.guid(l));
    let graphics = crate::graphics::graphics_of(m, key).map_or_else(Default::default, |g| g.resolved(m).into_owned());
    let omitted = crate::graphics::omitted_by_phase(m, &graphics);
    let shafts_not_cutting = crate::graphics::shafts_not_cutting(m, &graphics);
    let index = match (m.derived.made(&m.elements), omitted.is_empty()) {
        (Some(_), true) if among => None,
        (None, _) | (_, false) => Some(walls::Index::new_omitting(m, Some(&omitted))),
        _ => Some(walls::Index::new(m)),
    };
    let index = index.as_ref();
    let mut d = Drawing::new(view);
    (d.k, d.paper, d.detail, d.weights) = (k, paper_of(n, view.scale), detail_of(m, key), m.line_weights().at(n));
    let look = Look::of(m, key);
    let shown = |id: Id| look.shows(id);
    d.pattern_styles = look.pattern_styles();
    d.transparencies = look.transparencies();
    let range = plan_range_of(m, key, level, up);
    let found;
    let components = if let Some(redraw) = &redraw {
        redraw.components
    } else {
        found = plan_components(m, level, &range, up, component_window, among);
        &found
    };
    let (elements, only, kept, coloured_others, under_again, base) = match redraw {
        Some(r) => (r.elements, Some(r.only), Some(r.outlines), r.coloured, r.under, r.base),
        // Near the view only, where it asks: what lies farther draws nothing it shows.
        None if among => (plan_elements(m, key, level, &range, up, components, near), None, None, false, true, None),
        None => {
            let all = m.elements.iter().filter(|(id, e)| !matches!(e, Element::Component(_)) || components.contains_key(id));
            (near_only(m, key, all.map(|(id, e)| (*id, e)).collect(), near), None, None, false, true, None)
        }
    };
    let drawn = |id: Id| only.as_ref().is_none_or(|o| o.contains(&id));
    // What its passes draw for: all its elements, or those drawn again.
    let mine: Vec<(Id, &Element)> = match &only {
        Some(o) => elements.iter().filter(|(id, _)| o.contains(id)).copied().collect(),
        None => Vec::new(),
    };
    let mine: &[(Id, &Element)] = if only.is_some() { &mine } else { &elements };
    let all = || mine.iter().map(|(id, e)| (id, *e));
    // What it sees between its bottom and its view depth: drawn as the rest is, then lightened (its underlay).
    let mut underlay: std::collections::BTreeSet<Id> = std::collections::BTreeSet::new();
    let mut whole = false;
    // The scans it sees, under all the rest; then its CAD drawings.
    d.stage(stage::BEHIND);
    if !up && under_again {
        scans(&mut d, m, &range, &look);
        images(&mut d, m, key, level, &look, false);
        cad_imports(&mut d, m, key, level, &look);
    }
    // A ceiling plan isn't cropped: the crop region is the floor plan's.
    let crop = Crop::of(m, key).filter(|_| !up);
    // Cropped, annotation shows whole while its anchor is inside the crop, and not at all outside it.
    let inside = |p: P2| crop.is_none_or(|c| c.inside(p));
    // The plan's own annotation, by its annotation crop: past the crop region too, where that says.
    let noted = if up { crate::annotation_crop::Shown::all() } else { crate::annotation_crop::Shown::of(m, key) };
    // Every room of the level is found among the same lines, which take each wall's joins and heights to find: once.
    let rooms = crate::rooms::Rooms::new(m);
    // Each room it shows: its region, or that it is redundant. Its colour is a fill of that region behind the model, as
    // Revit's colour fill is: under whatever stands in the room and under a floor's lines, and over a floor's solid fill.
    let mut bounded: std::collections::BTreeMap<Id, (Option<geom::Region>, bool)> = std::collections::BTreeMap::new();
    let mut coloured_rooms = std::collections::BTreeSet::new();
    let resolved = crate::graphics::graphics_of(m, key).map_or_else(Default::default, |g| g.resolved(m).into_owned());
    // The view's analysis colours and the bands in force, worked out once.
    let analysis = resolved.surface_analysis.clone().map(|a| {
        let bands = a.bands(m);
        (a, bands)
    });
    // The ground's surface and its lines (outline, contours, pits' edges, labels), under all that stands on it: a wall or a
    // floor drawn before the ground was made is not covered by its grass, nor crossed by its outline.
    let topo_subs = |key: &'static str| !resolved.hides(key);
    d.stage(stage::GROUND);
    for (&id, e) in all().filter(|(id, _)| shown(**id)) {
        match e {
            Element::Toposolid(t) if t.level == level || toposolid_seen(m, t, &range).is_some() => {
                d.drawing(Some(id));
                d.owner = Some(id);
                // What its top is made of: the material painted on it, else its type's top layer's.
                let painted = t.params.get(crate::paint::KEY).and_then(|p| p.get("top")).and_then(serde_json::Value::as_str);
                let material = painted
                    .or_else(|| m.type_layers("toposolid", &t.type_name).first().map(|l| l.material.as_str()))
                    .and_then(|name| m.materials.get(name));
                // Analysis colours, where the view has them of it: its top in its bands, each part cut at the band's edge,
                // in place of its material's surface.
                let analysed = analysis.as_ref().filter(|(a, _)| a.colours(m, id));
                if let Some((a, bands)) = analysed {
                    for ([r, g, b], rings) in crate::site::colours::fills_in_plan(m, a, bands, id) {
                        d.fill(&rings, Rgb(r, g, b));
                    }
                }
                // Its own top only: a sub-division's place shows the sub-division's surface, never both. The view's surface
                // pattern override for it, where it has one, in place of its material's: at any detail, patterned or not.
                if !look.no_fill(id, false) && analysed.is_none() {
                    let rise = m.toposolid_thickness(t);
                    for (ring, plane) in m.toposolid_faces(t).iter() {
                        for piece in m.less_shafts_omitting(&plane.lift(ring), rise, Some(&shafts_not_cutting)).0 {
                            let replaced = override_patterns(
                                &mut d,
                                m,
                                std::slice::from_ref(&piece),
                                false,
                                (t.pattern_origin, t.pattern_angle, t.pattern_scale),
                            );
                            if !replaced
                                && d.detail == Detail::Fine
                                && let Some(x) = material
                            {
                                material_surface(&mut d, m, x, &piece, FAINT, (t.pattern_origin, t.pattern_angle, t.pattern_scale));
                            }
                        }
                    }
                }
                // Its lines over its surface, under all that stands on it: a wall cut over the ground hides its outline, its
                // contours and its pits' edges, as it hides its surface.
                if t.level != level && toposolid_seen(m, t, &range) == Some(true) {
                    underlay.insert(id);
                }
                // Its surface (its material's, or the view's analysis colours) is drawn under all the rest: the ground's pass.
                // A plan of another level whose cut plane passes through it cuts the ground over that plane: filled as what
                // a plan cuts is, in its top layer's cut pattern, its edge where the top comes through the plane.
                let cut_at = (t.level != level && toposolid_zone(m, t, &range) == Some(Zone::Cut)).then_some(range.cut);
                if let Some(z) = cut_at {
                    let over: Vec<Vec<P2>> = m
                        .toposolid_faces(t)
                        .iter()
                        .map(|(ring, plane)| geom::clip(ring, |q| plane.at(q) - z))
                        .filter(|r| r.len() >= 3 && geom::area(r).abs() > 1e-6)
                        .collect();
                    d.part(Part::Cut);
                    d.fill(&over, look.cut_fill(id, POCHE));
                    if let Some(layer) = m.type_layers("toposolid", &t.type_name).first().filter(|_| d.detail != Detail::Coarse) {
                        for ring in &over {
                            cut_layer(&mut d, m, layer, ring, P2(1.0, 0.0), f64::INFINITY);
                        }
                    }
                    // The edge: each side of a cut piece that lies in the cut plane, where its top comes through.
                    for (ring, plane) in m.toposolid_faces(t).iter() {
                        let piece = geom::clip(ring, |q| plane.at(q) - z);
                        for (a, b) in geom::ring_edges(&piece) {
                            if (plane.at(a) - z).abs() < 1e-6 && (plane.at(b) - z).abs() < 1e-6 && a.dist(b) > 1e-6 {
                                d.line(&[a, b], Pen::CUT, INK, false);
                            }
                        }
                    }
                    d.part(Part::Projection);
                }
                d.line(&t.boundary, BY_CATEGORY_OWN_COLOUR, FAINT, true);
                for hole in &t.openings {
                    d.line(hole, BY_CATEGORY_OWN_COLOUR, FAINT, true);
                }
                // Where what excavates it opens its top: the pits' edges.
                for (a, b) in crate::site::excavate::outlines(m, t) {
                    d.line(&[a, b], BY_CATEGORY_OWN_COLOUR, FAINT, false);
                }
                for c in crate::site::contours::shown(m, t) {
                    // Over the cut plane the ground is cut, not seen: no contour of it there.
                    if !topo_subs(c.sub.key()) || cut_at.is_some_and(|z| c.z >= z) {
                        continue;
                    }
                    d.sub(Some(c.sub.key()));
                    for (a, b) in c.lines {
                        d.line(&[a, b], BY_CATEGORY_OWN_COLOUR, FAINT, false);
                    }
                    d.sub(None);
                }
                // Its folding lines: where its top's planes meet, inside its outline; none with Smooth Shading.
                if topo_subs("toposolidfolding") {
                    d.sub(Some("toposolidfolding"));
                    for [a, b] in crate::site::topo::folds_shown(m, t) {
                        d.line(&[P2(a[0], a[1]), P2(b[0], b[1])], BY_CATEGORY_OWN_COLOUR, FAINT, false);
                    }
                    d.sub(None);
                }
                // A path's centreline, where the view shows it, and its curbs: each one's top edges.
                if let Some(spec) = t.path.as_ref().filter(|_| topo_subs("toposolidpath")) {
                    d.sub(Some("toposolidpath"));
                    d.line(&spec.centreline, BY_CATEGORY_OWN_COLOUR, FAINT, false);
                    d.sub(None);
                }
                for s in crate::site::path::stretches(m, t) {
                    let (a, b) = (P2(s.a[0], s.a[1]), P2(s.b[0], s.b[1]));
                    d.line(&[a, b], BY_CATEGORY, INK, false);
                    d.line(&[s.a_out, s.b_out], BY_CATEGORY, INK, false);
                }
                // Its contour labels: each elevation along its contour, its top uphill.
                if topo_subs("toposolidlabel") {
                    d.sub(Some("toposolidlabel"));
                    let px = (2.5 * sheet::DENSITY) as f32 * d.paper();
                    for l in crate::site::contours::labels(m, t) {
                        let (p0, p1) = (d.view.px(l.at), d.view.px(l.at + P2(l.angle.cos(), l.angle.sin()) * 1000.0));
                        let turned = (p1.1 - p0.1).atan2(p1.0 - p0.0);
                        d.text_turned(&m.units.length(l.height), p0, px, turned, INK);
                    }
                    d.sub(None);
                }
            }
            // A toposurface: its view's analysis colours, then its edges and its contour lines, in every plan whose range
            // reaches it, as the ground seen from above, under all that stands on it.
            Element::Toposurface(t) => {
                let kept = m.toposurface_kept(t);
                let Some(zone) = range.zone(kept.range.0, kept.range.1).filter(|z| *z != Zone::Above) else { continue };
                d.drawing(Some(id));
                d.owner = Some(id);
                if let Some((a, bands)) = analysis.as_ref().filter(|(a, _)| a.colours(m, id)) {
                    for ([r, g, b], rings) in crate::site::colours::fills_in_plan(m, a, bands, id) {
                        d.fill(&rings, Rgb(r, g, b));
                    }
                }
                if zone == Zone::Underlay {
                    underlay.insert(id);
                }
                for ring in &kept.edges {
                    d.line(ring, BY_CATEGORY_OWN_COLOUR, FAINT, true);
                }
                let cut = (zone == Zone::Cut).then_some(range.cut);
                for c in kept.contours(t.interval) {
                    if !topo_subs(c.sub.surface_key()) || cut.is_some_and(|z| c.z >= z) {
                        continue;
                    }
                    d.sub(Some(c.sub.surface_key()));
                    for (a, b) in c.lines {
                        d.line(&[a, b], BY_CATEGORY_OWN_COLOUR, FAINT, false);
                    }
                    d.sub(None);
                }
                if topo_subs("toposurfacefolding") {
                    d.sub(Some("toposurfacefolding"));
                    for (ring, _) in &kept.pieces {
                        d.line(ring, BY_CATEGORY_OWN_COLOUR, FAINT, true);
                    }
                    d.sub(None);
                }
            }
            _ => {}
        }
    }
    d.owner = None;
    d.stage(stage::ROOM_FILL);
    let under = d.prims.len();
    for (&id, e) in all().filter(|_| !up).filter(|(id, _)| shown(**id)) {
        let Element::Room(r) = e else { continue };
        d.drawing(Some(id));
        if r.level != level || !inside(r.point) {
            continue;
        }
        // A frozen room has its boundary: the level's lines are found only for those that don't.
        let (region, redundant) = match &r.kept {
            Some(k) => (k.at(m.room_area).cloned(), false),
            // Two rooms can't share a space: the one placed later is left unbounded, Revit's redundant room.
            None => match rooms.loop_at_in_phase(r.level, m.room_area, r.point, look.phase()) {
                Some(g) if rooms.before_in_phase(r, &g, look.phase()).is_some() => (None, true),
                g => (g, false),
            },
        };
        if let (Some([red, green, blue]), Some(g)) = (m.room_colour(r), &region) {
            let rings: Vec<Vec<P2>> = std::iter::once(g.outer.clone()).chain(g.holes.iter().cloned()).collect();
            d.owner = Some(id);
            d.fill(&rings, Rgb(red, green, blue));
            coloured_rooms.insert(id);
        }
        bounded.insert(id, (region, redundant));
    }
    // An area plan's areas, filled in their types' colours under the building, as rooms' colours are.
    let area_set = if up { None } else { crate::areas::set_shown(m, key) };
    // One line moved changes loops all over: an area plan is drawn whole each time.
    whole |= area_set.is_some();
    let mut measured: std::collections::BTreeMap<Id, Result<f64, crate::model::Unbound>> = std::collections::BTreeMap::new();
    for (&id, e) in all().filter(|(id, _)| shown(**id)) {
        let Element::Area(a) = e else { continue };
        if area_set.is_none() || a.level != level || a.set(m) != area_set {
            continue;
        }
        let region = rooms.areas().bound(id, a);
        if let (Ok(g), Some(t)) = (&region, m.area_types.get(&a.type_name)) {
            let rings = holed(&g.outer, &g.holes);
            let [red, green, blue] = t.color;
            d.drawing(Some(id));
            d.owner = Some(id);
            d.fill(&rings, Rgb(red, green, blue));
        }
        measured.insert(id, region.map(|g| g.area()));
    }
    let coloured = coloured_others || !coloured_rooms.is_empty();
    let room_boxes: std::collections::BTreeMap<Id, Option<[f64; 4]>> =
        bounded.iter().map(|(id, (g, _))| (*id, g.as_ref().map(|g| geom::ring_box(&g.outer, 0.0)))).collect();
    // Floors whose tops it sees, from the cut plane down to the view depth: their outlines and their
    // openings', the holes shafts cut in them, and a sloped one's slope arrow; a framed one's members under its top, in hidden
    // line, where the plan shows Floors > Framing Lines (a framed roof's, below, where it shows Roofs > Framing Lines).
    let (joist_lines, rafter_lines) = (!resolved.hides("floorframingline"), !resolved.hides("roofframingline"));
    // Each slab piece's division, cut once for this pass however many pieces
    // of a room's set are drawn against it (the internal edges below).
    let mut slab_divisions: BTreeMap<Id, Vec<crate::model::OutlineRegion>> = BTreeMap::new();
    // A toposolid's contours by their subcategory, its labels, and its folding lines (hidden unless a view shows them).
    d.stage(stage::FLOOR);
    for (&id, e) in all().filter(|_| !up).filter(|(id, _)| shown(**id)) {
        let Element::Floor(f) = e else { continue };
        d.drawing(Some(id));
        let top = m.floor_top_at(f, look.phase());
        let (lo, hi) = f.boundary.iter().map(|q| top.at(*q)).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), z| (lo.min(z), hi.max(z)));
        // Paving on the ground shows with the ground, which a plan draws whole however high or low it lies.
        let on_ground = f.hardscape.as_ref().is_some_and(|h| h.ground.is_some());
        if !on_ground && (hi < range.depth - TOL || lo > range.cut) {
            continue;
        }
        if range.under(hi) && !on_ground {
            underlay.insert(id);
        }
        d.owner = Some(id);
        // Surface overrides also work on an unpatterned material and at coarse detail.
        let material = m.floor_layers_at(f, look.phase()).first().and_then(|l| m.materials.get(&l.material));
        // The holes the voids of what is on its faces cut it with, where they are just under its top (T16b).
        let cut_by = slab_holes(m, id, crate::hosting::FaceRole::Top, Some(&omitted));
        // The cells this plan draws, read once: the original boundary stands
        // outside every cell with a composition of its own in this phase, the
        // cell's perimeter being the line drawn over its stretch (below).
        let regions = crate::room_outline::regions_read(m, e, id, look.phase());
        // Where two regions of one room and one composition meet — across
        // the pieces of the set as within this slab — no line stands: not
        // the original boundary where it coincides with that meeting, the
        // suppression inside a cell of its own kept as it was.
        let internal = slab_internal_edges(m, id, look.phase(), regions.as_deref(), &mut slab_divisions);
        let boundary_lines: Vec<Vec<P2>> =
            crate::room_outline::boundary_outside_own_cells(m, e, look.phase(), &f.boundary, regions.as_deref().unwrap_or(&[]))
                .iter()
                .flat_map(|ring| crate::room_outline::lines_outside_internal_edges(ring, &internal))
                .collect();
        if !look.no_fill(id, false) {
            for (face, rise) in m.floor_slabs_at(f, look.phase()) {
                for piece in less_holes(m.less_shafts_excluding(&face, rise, Some(&shafts_not_cutting), &f.shaft_exclusions).0, &cut_by) {
                    let replaced = override_patterns(
                        &mut d,
                        m,
                        std::slice::from_ref(&piece),
                        false,
                        (f.pattern_origin, f.pattern_angle, f.pattern_scale),
                    );
                    if !replaced
                        && d.detail == Detail::Fine
                        && let Some(x) = material
                    {
                        material_surface(&mut d, m, x, &piece, FAINT, (f.pattern_origin, f.pattern_angle, f.pattern_scale));
                    }
                }
            }
        }
        for ring in boundary_lines.iter().chain(&f.openings).chain(&cut_by) {
            d.line(ring, BY_CATEGORY_OWN_COLOUR, FAINT, true);
        }
        // A layer demolished in this view's phase: marked over the floor's whole face in the
        // demolished override, as a demolished element is. The outline alone was invisible in a
        // real plan — it lies under the walls round the floor, drawn after it — so the face
        // itself is washed and hatched in the override's colour. By category it would look as
        // the floor already does, so only an override that says something draws it.
        if let Some(style) = look.demolished().map(|o| &o.projection).filter(|s| !s.is_empty())
            && !m.floor_demolished_layers_at(f, look.phase()).is_empty()
        {
            let color = style.color.map_or(INK, |[r, g, b]| Rgb(r, g, b));
            let pen = style.weight.unwrap_or(Pen::PROJECTION);
            let wash = Rgb(
                ((u16::from(color.0) + 3 * u16::from(PAPER.0)) / 4) as u8,
                ((u16::from(color.1) + 3 * u16::from(PAPER.1)) / 4) as u8,
                ((u16::from(color.2) + 3 * u16::from(PAPER.2)) / 4) as u8,
            );
            for (face, rise) in m.floor_slabs_at(f, look.phase()) {
                for piece in less_holes(m.less_shafts_excluding(&face, rise, Some(&shafts_not_cutting), &f.shaft_exclusions).0, &cut_by) {
                    d.fill(std::slice::from_ref(&piece), wash);
                    hatch(&mut d, &piece, Pattern::Diagonal, P2(1.0, 0.0), color, 250.0, P2(0.0, 0.0));
                }
            }
            for ring in boundary_lines.iter().chain(&f.openings) {
                if style.dash.is_some() {
                    d.dashed(ring, pen, color, true);
                } else {
                    d.line(ring, pen, color, true);
                }
            }
        }
        // A top layer new in this view's phase: washed and hatched over the face in
        // the new-work override, as a demolished one is. Only the layer the plan sees
        // paints the face; a new layer under the structure shows in section and 3D.
        // Regions with a composition of their own repaint over this below.
        if let Some(style) = look.new_work().map(|o| &o.projection).filter(|s| !s.is_empty())
            && m.floor_layer_statuses_at(f, look.phase()).first() == Some(&crate::model::LayerStatus::New)
        {
            let color = style.color.map_or(INK, |[r, g, b]| Rgb(r, g, b));
            let pen = style.weight.unwrap_or(Pen::PROJECTION);
            let wash = Rgb(
                ((u16::from(color.0) + 3 * u16::from(PAPER.0)) / 4) as u8,
                ((u16::from(color.1) + 3 * u16::from(PAPER.1)) / 4) as u8,
                ((u16::from(color.2) + 3 * u16::from(PAPER.2)) / 4) as u8,
            );
            for (face, rise) in m.floor_slabs_at(f, look.phase()) {
                for piece in less_holes(m.less_shafts_excluding(&face, rise, Some(&shafts_not_cutting), &f.shaft_exclusions).0, &cut_by) {
                    d.fill(std::slice::from_ref(&piece), wash);
                    hatch(&mut d, &piece, Pattern::Diagonal, P2(1.0, 0.0), color, 250.0, P2(0.0, 0.0));
                }
            }
            for ring in boundary_lines.iter().chain(&f.openings) {
                if style.dash.is_some() {
                    d.dashed(ring, pen, color, true);
                } else {
                    d.line(ring, pen, color, true);
                }
            }
        }
        // The regions the rooms of this phase cut it into, where it has an outline
        // snapshot there: each region's boundary at the finished faces, and a region with
        // a composition of its own in its top layer's surface, washed where that layer is
        // new or demolished in this phase, as the whole floor's is.
        if let Some(regions) = &regions {
            for region in regions {
                if region.boundary.len() < 3 {
                    continue;
                }
                if region.has_own()
                    && !look.no_fill(id, false)
                    && d.detail == Detail::Fine
                    && let Some(material) =
                        crate::room_outline::region_layers(m, e, region, look.phase()).first().and_then(|l| m.materials.get(&l.material))
                {
                    material_surface(&mut d, m, material, &region.boundary, FAINT, (f.pattern_origin, f.pattern_angle, f.pattern_scale));
                }
                let perimeter = crate::room_outline::lines_outside_internal_edges(&region.boundary, &internal);
                if region.has_own() {
                    match crate::room_outline::region_statuses(m, e, region, look.phase()).first() {
                        Some(crate::model::LayerStatus::Demolished) => {
                            status_band_lines(&mut d, look.demolished(), &region.boundary, &perimeter)
                        }
                        Some(crate::model::LayerStatus::New) => status_band_lines(&mut d, look.new_work(), &region.boundary, &perimeter),
                        _ => {}
                    }
                }
                for line in &perimeter {
                    d.line(line, BY_CATEGORY_OWN_COLOUR, FAINT, line.len() > 2);
                }
            }
        }
        // A shaped one's creases: the edges of each of its planes, as thin as its outline.
        if !f.shape.is_empty() {
            for (loops, _) in m.shape_planes_at(f, look.phase()).unwrap_or_default() {
                for ring in &loops {
                    d.line(ring, BY_CATEGORY_OWN_COLOUR, FAINT, true);
                }
            }
        }
        holes(&mut d, m, &look, &m.floor_slabs_at(f, look.phase()), Some(&shafts_not_cutting), Some(&omitted), &f.shaft_exclusions);
        d.drawing(Some(id));
        if joist_lines
            && m.floor_framing_at(f, look.phase()).is_some()
            && let Ok(Some(framing)) = crate::framing::floor::floor_at(m, id, look.phase())
        {
            for member in &framing.members {
                let sub = crate::graphics::framing_line_of(false, member.role);
                if resolved.hides(sub) {
                    continue;
                }
                d.sub(Some(sub));
                d.line(&framing.ring(member), BY_CATEGORY, INK, true);
            }
            d.sub(None);
        }
        if let Some([tail, head]) = f.arrow.filter(|_| f.slope != 0.0) {
            slope_arrow(&mut d, tail, head, f.slope);
        }
    }
    if coloured {
        d.solid_fills_under(under, stage::FLOOR_SOLID);
    }
    // Components it sees, in projection, as Revit draws furniture: whole while any of one is under
    // the cut plane and over the view depth, or over the cut and under the top where a plan shows its category there
    // (casework, generic models); and the symbols of those on its level.
    d.stage(stage::COMPONENT);
    shapes.prepare(all().filter_map(|(id, e)| match e {
        Element::Component(c) if shown(*id) => Some((components.get(id)?, c)),
        _ => None,
    }));
    let mut painted = PaintedTops::default();
    let mut boxed: [Vec<Id>; 2] = Default::default();
    for (&id, e) in all().filter(|(id, _)| shown(**id)) {
        let Element::Component(c) = e else { continue };
        d.drawing(Some(id));
        d.owner = Some(id);
        // A fitting whose runs this plan draws as one line shows its single-line symbol, not its body (`routing::display`).
        let fitting = m.families.get(&c.family).and_then(|f| f.routing.as_ref().map(|r| (r.carrier, f.category.graphics_category())));
        let single = fitting.is_some_and(|(carrier, _)| !crate::routing::display::double(carrier, d.detail));
        let candidate = components.get(&id);
        let mut pieces = Vec::new();
        if let Some(candidate) = candidate.filter(|p| p.forms && !single) {
            let paint = d.detail == Detail::Fine && crate::paint::painted_at_all(m, c);
            let ((bottom, top), placed) = shapes.pieces(candidate, c, component_window, paint || !c.void_cuts.is_empty());
            // One in the ground with its pipes shows as they do.
            let buried = bottom <= range.top && crate::irrigation::follow::fits(m, c);
            if !placed.is_empty() && (bottom < range.cut && top > range.depth || over_cut(m, e, &range, bottom) || buried) {
                if range.under(top) {
                    underlay.insert(id);
                }
                pieces = placed;
                // Forms hidden at this detail level, or drawn in a subcategory the view hides, are excluded from both drawing and occlusion.
                let piece_count = pieces.len();
                let draws = |p: &crate::family::Piece| plan_draws(p, d.detail, range.cut) && !p.sub.is_some_and(|k| resolved.hides(k));
                let column = m.is_column(c);
                if column {
                    // A column is cut, with the walls and the other columns below: here, what is seen of it under the cut.
                    let cut = shapes.column_cut(c, range.cut);
                    let by_project = !c.void_cuts.is_empty();
                    pieces = under_column_cut(&pieces, &cut, range.cut, by_project, draws);
                    outlined(&mut d, m, &pieces, look.no_fill(id, false), |_, _, _| {});
                } else {
                    pieces.retain(draws);
                    component(&mut d, m, &pieces, look.no_fill(id, false), |_, _, _| {});
                }
                if fitting.is_some_and(|(carrier, _)| {
                    let duct = carrier == crate::routing::Carrier::Duct;
                    !resolved.hides(if duct { "ductinsulation" } else { "pipeinsulation" })
                }) {
                    fitting_insulation(&mut d, m, c, &pieces);
                }
                let [lo, hi] = d.view.shown();
                let seen = |p: &crate::family::Piece| {
                    bounds(&p.outline).is_some_and(|(a, b)| a.0 <= hi.0 && b.0 >= lo.0 && a.1 <= hi.1 && b.1 >= lo.1)
                };
                if paint && pieces.iter().any(seen) {
                    let local = (!column && c.void_cuts.is_empty() && pieces.len() == piece_count).then(|| shapes.local(candidate, c));
                    painted.draw(&mut d, m, local, c, &pieces, (range.cut, range.depth));
                }
            }
        }
        nested_picks(&mut d, m, (id, c), &pieces, c.level == level);
        let mut drew_model_lines = false;
        if candidate.is_some_and(|p| p.model_lines) {
            for ([a, b], sub) in m.component_model_lines(c, Some(d.detail), true) {
                if model_line_in_plan([a, b], &range) {
                    d.sub(sub);
                    d.line(&[P2(a[0], a[1]), P2(b[0], b[1])], BY_CATEGORY, INK, false);
                    drew_model_lines = true;
                }
            }
        }
        d.sub(None);
        // The symbols are annotation of the component's level and use their own detail visibility.
        let mut drew_marks = false;
        if let Some(valve) = crate::irrigation::symbol::in_a_box(m, c).filter(|_| c.level == level) {
            // Over the pipes, once they are drawn.
            boxed[usize::from(valve)].push(id);
        } else if c.level == level {
            if let Some(plant) = m.plant_marks(c, m.guid(id)) {
                let style = m.families.get(&c.family).and_then(|f| crate::plants::generic::line_style(f, &c.type_name));
                let bloom = resolved.season.and_then(|month| {
                    let f = m.families.get(&c.family)?;
                    let color = crate::site::season::flower(m, f, &c.type_name, month)?;
                    let spread = crate::plants::generic::bucket(crate::plants::generic::shown(m, f, c)?.spread);
                    let at = m.component_placement(c).origin;
                    Some((color, P2(at[0], at[1]), spread))
                });
                drew_marks = !plant.is_empty();
                plant_marks(&mut d, m, plant, style, &|s| resolved.hides(s), false, bloom);
            } else if let Some(shown) = crate::irrigation::symbol::of_component(m, c, crate::graphics::scale_of(m, key)) {
                // An irrigation head's or valve's symbol, at its size on this plan's paper, a head's throw and coverage apart.
                drew_marks = !shown.is_empty();
                plant_marks(&mut d, m, shown, None, &|s| resolved.hides(s), false, None);
            } else {
                // A fitting's symbol is in its category's Single-Line Symbols, which a view hides apart from its body.
                let own = fitting.and_then(|(_, category)| {
                    crate::graphics::SUBCATEGORIES.iter().find(|s| s.parent == category && s.key.ends_with("symbol")).map(|s| s.key)
                });
                let shown: Vec<_> =
                    m.component_marks_in(c, d.detail).into_iter().map(|(mark, sub, color)| (mark, sub.or(own), color)).collect();
                drew_marks = shown.iter().any(|(_, sub, _)| !sub.is_some_and(|s| resolved.hides(s)));
                tagged_marks(&mut d, m, shown, &|sub| resolved.hides(sub));
            }
        }
        if !up
            && (drew_model_lines || drew_marks)
            && !underlay.contains(&id)
            && let Some(candidate) = candidate
            && shapes.in_underlay(candidate, c, &range)
        {
            underlay.insert(id);
        }
    }
    // Walls and columns below the cut plane, as seen from it; past the bottom, faint.
    d.stage(stage::SEEN);
    for (id, o, top) in seen_below(m, mine, level, &range, &look, index, Some(d.detail)).into_iter().filter(|_| !up) {
        d.drawing(Some(id));
        d.owner = Some(id);
        // A curb with a line of its own is filled stretch by stretch, and outlined on both sides where it closes.
        let swept = m.elements.get(id).and_then(|e| crate::site::curb::Swept::of(m, e));
        let rings = swept.as_ref().map_or_else(|| vec![o.clone()], |b| b.rings());
        if !look.no_fill(id, false) {
            let pieces = swept.as_ref().map_or_else(|| vec![o.clone()], |b| b.pieces());
            let replaced = override_patterns(&mut d, m, &pieces, false, (P2(0.0, 0.0), 0.0));
            // A curb's top in its material, as the paving and the ground beside it show theirs.
            if !replaced
                && d.detail == Detail::Fine
                && let Some(Element::Curb(run)) = m.elements.get(id)
                && let Some(x) = m.types.runs.get("curb").and_then(|t| t.get(&run.type_name)).and_then(|t| m.materials.get(&t.material))
            {
                let [r, g, b] = x.color;
                // Not by its rings: a canvas fills each ring of a fill by itself, and the inner one is what the curb goes round.
                d.fill(&pieces, Rgb(r, g, b));
                for piece in &pieces {
                    material_surface(&mut d, m, x, piece, FAINT, (P2(0.0, 0.0), 0.0));
                }
            }
        }
        // Past the bottom, in the underlay: lightened with the rest of it. A curb is the ground's, drawn as it is.
        if range.under(top) && !matches!(m.elements.get(id), Some(Element::Curb(_))) {
            underlay.insert(id);
        }
        let ink = INK;
        for ring in &rings {
            d.line(ring, BY_CATEGORY, ink, true);
        }
        // A door or window rising past a wall's top notches it: the notch's sides, seen from above.
        if matches!(m.elements.get(id), Some(Element::Wall(_))) {
            for side in walls::notches(m, id) {
                d.line(&side, BY_CATEGORY, ink, false);
            }
        }
    }
    // A slanted wall leans across the plan: below the cut plane the plan sees its foot, and the top of one that stops under the
    // plane, in projection, but where what is cut covers them.
    d.stage(stage::SLANT);
    for (&id, e) in all().filter(|_| !up).filter(|(id, _)| shown(**id)) {
        // A roof's fascias and gutters ([`crate::fascia`], [`crate::gutter`]), as a wall's sweeps: cut, or seen from above down to the view depth.
        if let Element::Roof(_) = e {
            d.drawing(Some(id));
            // Each in its subcategory of Roofs (Fascias, Gutters), none drawn where it is hidden.
            type Builds = fn(&Model, Id) -> Vec<walls::sweeps::Built>;
            let parts: [(&'static str, Builds); 2] = [("rooffascia", crate::fascia::built), ("roofgutter", crate::gutter::built)];
            for (sub, built) in parts {
                if resolved.hides(sub) {
                    continue;
                }
                d.sub(Some(sub));
                for b in built(m, id) {
                    if b.top <= range.depth - TOL || b.bottom > range.cut {
                        continue;
                    }
                    d.owner = Some(id);
                    if b.bottom < range.cut && b.top > range.cut {
                        for ring in crate::family::views::plan_cut_outlines(&b.tris, range.cut) {
                            d.line(&ring, Pen::CUT, INK, true);
                        }
                    } else {
                        d.line(&b.footprint, BY_CATEGORY, INK, true);
                    }
                }
            }
            d.sub(None);
            continue;
        }
        // A truss: a line for each ply, tails and all, with a tick where it bears; at fine detail, as wide as it is. Dashed where
        // it is overhead or under a roof the plan sees whole from above, as what is hidden is; where the plan's cut goes through its
        // roof, solid, as a framing plan has it.
        if let Element::Truss(t) = e {
            if !truss_shows(m, id, t, level, &range) {
                continue;
            }
            truss(&mut d, m, id, t, &range, |roof| shown(roof) && roof_from_above(&range, m.roof_heights(roof)));
            continue;
        }
        // A downspout: cut, its pipe's outline in the cut pen; under the cut, what it covers seen from above.
        if let Element::Downspout(ds) = e {
            let Ok(shape) = crate::downspout::shape(m, ds) else { continue };
            let (lo, hi) = shape.span();
            if hi <= range.depth - TOL || lo > range.cut {
                continue;
            }
            d.drawing(Some(id));
            d.owner = Some(id);
            if hi > range.cut {
                for ring in crate::family::views::plan_cut_outlines(&shape.tris(), range.cut) {
                    d.line(&ring, Pen::CUT, INK, true);
                }
            } else {
                d.line(&shape.plan(), BY_CATEGORY, INK, true);
            }
            continue;
        }
        let Element::Wall(w) = e else { continue };
        d.drawing(Some(id));
        // Its sweeps ([`walls::sweeps`]): one the cut plane crosses, its cut outline in the cut pen; one under it, down to the
        // view depth, what it covers seen from above.
        for b in walls::sweeps::built_in_phase(m, id, index, look.phase()) {
            if b.top <= range.depth - TOL || b.bottom > range.cut {
                continue;
            }
            d.owner = Some(id);
            let cut = b.bottom < range.cut && b.top > range.cut;
            if let Some(arc) = b.arc {
                let part = d.part;
                d.part(if cut { Part::Cut } else { Part::Projection });
                let tolerance = (0.25 / d.view.scale).clamp(0.001, 0.5);
                for ring in arc.plan(cut.then_some(range.cut), tolerance) {
                    d.line(&ring, if cut { Pen::CUT } else { BY_CATEGORY }, INK, true);
                }
                d.part(part);
            } else if cut {
                for ring in crate::family::views::plan_cut_outlines(&b.tris, range.cut) {
                    d.line(&ring, Pen::CUT, INK, true);
                }
            } else {
                d.line(&b.footprint, BY_CATEGORY, INK, true);
            }
        }
        if w.slant == 0.0 || crate::curtain::pattern(m, w).is_some() {
            continue;
        }
        let (lo, hi) = (m.base_z(w), m.top_z(w));
        if !(range.depth - TOL < hi && lo <= range.cut) {
            continue;
        }
        let cut = if m.spans(w, range.cut) { walls::plan_cut_in_phase(m, id, index, range.cut, look.phase()) } else { Vec::new() };
        let covers: Vec<Vec<P2>> = cut.iter().flat_map(|r| walls::convex_pieces(r)).collect();
        let covers: Vec<&[P2]> = covers.iter().map(Vec::as_slice).collect();
        // Its foot, unless seen below whole already (`seen_below` outlines it); its top when it stops under the plane.
        let mut seen = Vec::new();
        if m.spans(w, range.cut) {
            seen.push(walls::outline_at_in_phase(m, id, index, lo + 1e-3, look.phase()));
        }
        if hi <= range.cut {
            seen.push(walls::outline_at_in_phase(m, id, index, hi - 1e-3, look.phase()));
        }
        d.owner = Some(id);
        for ring in seen {
            let mut closed = ring.clone();
            closed.extend(ring.first().copied());
            for part in lines_outside_columns(&closed, &covers) {
                d.line(&part, BY_CATEGORY, INK, false);
            }
        }
    }
    // A column or a beam the cut plane passes through that leans, climbs or changes its section reaches past its cut: what of it
    // is under the plane is seen from above, down to the view depth, in projection; what of a column is over it, up to the view
    // range's top, in the line its type says. A reflected ceiling plan looks the other way: it sees what is over its cut.
    for (&id, e) in all().filter(|(id, _)| shown(**id)) {
        // A beam drawn as one line has no outline to go past its cut.
        if !m.reaches_past_its_cut(e) || crate::runs::one_line(m, e, d.detail).is_some() {
            continue;
        }
        let Some((lo, hi)) = m.member_heights(e).filter(|(lo, hi)| *lo <= range.cut && range.cut < *hi) else { continue };
        let finished = shows_finish(&look, e);
        let by = |part: &Element| if finished { m.member_reach(part, look.phase()) } else { 0.0 };
        d.drawing(Some(id));
        d.owner = Some(id);
        // Nothing twice: the cut's own outline is drawn in the cut's pen.
        let cut: Vec<Vec<P2>> = m.member_between(e, by, range.cut, range.cut).iter().flat_map(|r| walls::convex_pieces(r)).collect();
        let cut: Vec<&[P2]> = cut.iter().map(Vec::as_slice).collect();
        let past = |from: f64, to: f64| -> Vec<Vec<P2>> {
            if to - from <= TOL {
                return Vec::new();
            }
            let closed = m.member_between(e, by, from, to).into_iter().map(|r| r.iter().chain(r.first()).copied().collect::<Vec<P2>>());
            closed.flat_map(|r| lines_outside_columns(&r, &cut)).collect()
        };
        if up {
            // Up to the ceiling it goes through, which hides the rest of it.
            let at = m.column_at(e, range.cut);
            let under = elements.iter().filter(|(id, _)| e.column().is_some() && shown(*id)).filter_map(|(_, o)| match o {
                Element::Ceiling(c) if geom::contains(&c.boundary, at) && ceiling_seen(m, c, &range, look.phase()) => {
                    m.ceiling_under_at(c, at, look.phase()).map(|p| p.at(at))
                }
                _ => None,
            });
            let top = under.fold(hi.min(range.top), f64::min);
            for line in past(range.cut, top) {
                d.line(&line, BY_CATEGORY, INK, false);
            }
            continue;
        }
        for line in past(lo.max(range.depth), range.cut) {
            d.line(&line, BY_CATEGORY, INK, false);
        }
        let Some(over) = m.above_cut(e) else { continue };
        for line in past(range.cut, hi.min(range.top)) {
            let pts: Vec<(f32, f32)> = line.iter().map(|p| d.view.px(*p)).collect();
            if over == crate::lines::SOLID || m.line_patterns.contains_key(&over) {
                let pattern = Some(over.clone()).filter(|n| n != crate::lines::SOLID);
                let style = crate::lines::LineStyle { pen: BY_CATEGORY, color: [INK.0, INK.1, INK.2], pattern, cap: d.cap };
                d.styled(m, &style, pts, false);
            } else {
                let dash = d.dash(&DASHED);
                d.stroke(pts, BY_CATEGORY, INK, dash, false);
            }
        }
    }
    // A run's centre line, faint and dashed, where it is seen but not cut: Revit's mark of a beam, and where to pick it. One drawn
    // as a line at this detail level is that line, in its category's pen, seen or cut; over the cut plane, it is drawn with
    // what is overhead.
    d.stage(stage::RUN_LINE);
    for (&id, e) in all().filter(|_| !up).filter(|(id, _)| shown(**id)) {
        // A curb is drawn by its outline alone; a pipe, a duct, a tray and a conduit by `routed_runs`.
        if matches!(e, Element::Curb(_)) || crate::routing::preference::routed(e).is_some() {
            continue;
        }
        let Some(g) = m.run_geom(e).filter(|g| !g.vertical()) else { continue };
        d.drawing(Some(id));
        let (lo, hi) = g.z_span();
        let line = crate::runs::one_line(m, e, d.detail);
        let seen = range.depth - TOL < hi && if line.is_some() { lo <= range.cut } else { hi <= range.cut };
        let over = line.is_none() && range.cut < lo && lo <= range.top;
        if seen || over {
            if seen && range.under(hi) {
                underlay.insert(id);
            }
            d.owner = Some(id);
            if let Some(line) = line {
                d.line(&line, BY_CATEGORY, INK, false);
                continue;
            }
            let line = if g.bent.is_some() { m.member_line(e) } else { vec![P2(g.a[0], g.a[1]), P2(g.b[0], g.b[1])] };
            let pts = line.iter().map(|p| d.view.px(*p)).collect();
            let dash = d.dash(&[14.0, 5.0]);
            d.stroke(pts, BY_CATEGORY_OWN_COLOUR, FAINT, dash, false);
        }
    }
    // Pipes, ducts, cable trays and conduits: one line or two by the detail level, broken under one another, marked where
    // they rise or drop.
    if !up {
        let routed = Routed { range: &range, look: &look, graphics: &resolved, index, scale: crate::graphics::scale_of(m, key) };
        routed_runs(&mut d, m, mine, &elements, &routed, &mut underlay);
    }
    // Looking up from its cut, a reflected ceiling plan sees the beams and columns over it, up to the ceilings: their outlines,
    // in projection, or a beam's line where it is one, over the cut or through it. One over a ceiling it lies above is hidden by
    // that ceiling.
    d.stage(stage::OVERHEAD);
    if up {
        // Of every element: one not drawn again may hide one that is.
        let ceilings: Vec<&Ceiling> = elements
            .iter()
            .map(|(id, e)| (id, *e))
            .filter(|(id, _)| shown(**id))
            .filter_map(|(_, e)| match e {
                Element::Ceiling(c) => Some(c),
                _ => None,
            })
            .filter(|c| ceiling_seen(m, c, &range, look.phase()))
            .collect();
        for (&id, e) in all().filter(|(id, _)| shown(**id)) {
            if !matches!(e, Element::Beam(_)) && e.column().is_none() {
                continue;
            }
            d.drawing(Some(id));
            let Some((outline, bottom, top)) = stands(m, id, e, index, &look) else { continue };
            let line = crate::runs::one_line(m, e, d.detail);
            let over = range.cut < if line.is_some() { top } else { bottom };
            if !(over && bottom <= range.top) || outline.is_empty() {
                continue;
            }
            let mid = outline.iter().fold(P2(0.0, 0.0), |s, p| s + *p) * (1.0 / outline.len() as f64);
            let hidden = ceilings.iter().any(|c| {
                geom::contains(&c.boundary, mid)
                    && m.ceiling_under_at(c, mid, look.phase()).is_some_and(|under| under.at(mid) <= bottom + TOL)
            });
            if !hidden {
                d.owner = Some(id);
                match line {
                    Some(line) => d.line(&line, BY_CATEGORY, INK, false),
                    None => d.line(&outline, BY_CATEGORY, INK, true),
                }
            }
        }
    }
    let curtains = curtains_in_plan(m, mine, &range, shown);
    d.stage(stage::CURTAIN_SEEN);
    for wall in curtains.iter().filter(|_| !up) {
        d.drawing(Some(wall.0));
        if range.under(m.own_top(wall.1)) {
            underlay.insert(wall.0);
        }
        curtain_plan(&mut d, m, &look, wall, &range, true);
    }
    d.part(Part::Cut);
    // A wall with layers of a function the view hides (Walls > Finish) is cut as its other layers: their bands, where the
    // whole wall's outline was.
    let layered = |outlines: Vec<(Id, Vec<P2>)>| -> Vec<(Id, Vec<P2>)> {
        outlines
            .into_iter()
            .flat_map(|(id, o)| match m.wall(id).filter(|_| hides_layers_of(m, &look, id)) {
                Some(w) => {
                    let geometry = walls::layer_geometry_at_in_phase(m, id, index, Some(range.cut), look.phase());
                    let layers = m.wall_layers_at(w, look.phase());
                    layers
                        .iter()
                        .enumerate()
                        .filter(|(_, l)| !look.hides_layer(l.function))
                        .flat_map(|(k, _)| walls::profile::clip(w, range.cut - m.own_base(w), &geometry.band(k)))
                        .filter(|r| r.len() >= 3 && geom::area(r).abs() > 1e-6)
                        .map(|r| (id, r))
                        .collect::<Vec<_>>()
                }
                None => vec![(id, o)],
            })
            .collect()
    };
    let cut_detail = d.detail;
    let family_columns =
        |elements: &[(Id, &Element)], shapes: &mut PlanShapes<'_>| family_column_cuts(m, elements, range.cut, &look, cut_detail, shapes);
    // What materials' priorities have a say over is cut as they leave each of its layers ([`view3d::weave::level`]); a framed
    // wall as it always is, its members in the place of its structure.
    let weaves = |id: Id, e: &Element| {
        m.material_priorities && view3d::weave::kind(m, id, e).is_some() && m.wall(id).is_none_or(|w| m.wall_framing(w).is_none())
    };
    let woven = |outlines: Vec<(Id, Vec<P2>)>| -> Vec<(Id, Vec<view3d::weave::Ring>)> {
        use rayon::prelude::*;
        let mut by: std::collections::BTreeMap<Id, Vec<view3d::weave::Ring>> = std::collections::BTreeMap::new();
        for (id, o) in outlines {
            by.entry(id).or_default().push((None, o));
        }
        by.into_par_iter()
            .filter_map(|(id, whole)| {
                let e = m.elements.get(id)?;
                let rings = match e {
                    Element::Wall(w) if !m.wall_layers_at(w, look.phase()).is_empty() => {
                        let geometry = walls::layer_geometry_at_in_phase(m, id, index, Some(range.cut), look.phase());
                        let band = |k| walls::profile::clip(w, range.cut - m.own_base(w), &geometry.band(k));
                        let count = m.wall_layers_at(w, look.phase()).len();
                        (0..count)
                            .flat_map(|k| band(k).into_iter().map(move |r| (Some(k), r)))
                            .filter(|(_, r)| r.len() >= 3 && geom::area(r).abs() > 1e-6)
                            .collect()
                    }
                    // What its solid is there: a steel beam's web, where that is all the plane passes through.
                    _ => {
                        let cut = view3d::weave::cut_at(m, id, e, range.cut, (index, Some(&shafts_not_cutting), look.phase()));
                        if cut.is_empty() { whole } else { cut }
                    }
                };
                let mut rings = view3d::weave::level(m, id, e, rings, range.cut, (index, Some(&shafts_not_cutting), look.phase()));
                if let Element::Wall(w) = e {
                    let layers = m.wall_layers_at(w, look.phase());
                    rings.retain(|(k, _)| k.and_then(|k| layers.get(k)).is_none_or(|l| !look.hides_layer(l.function)));
                }
                Some((id, rings))
            })
            .collect()
    };
    let bands;
    // What is cut of some elements: their outlines, and the rings of the layers of those cut by priority.
    type Cut = (Vec<(Id, Vec<P2>)>, Vec<(Id, Vec<view3d::weave::Ring>)>);
    let cut = |of: &[(Id, &Element)]| -> Cut {
        let all = cut_outlines(m, of, range.cut, &look, index, Some(d.detail));
        let (by_priority, plain): (Vec<_>, Vec<_>) =
            all.into_iter().partition(|(id, _)| m.elements.get(*id).is_some_and(|e| weaves(*id, e)));
        let cut = woven(by_priority);
        let mut out = layered(plain);
        if !cut.is_empty() {
            out.extend(cut.iter().flat_map(|(id, rings)| rings.iter().map(|(_, r)| (*id, r.clone()))));
            out.sort_by_key(|(id, _)| *id);
        }
        (out, cut)
    };
    let outlines = match kept {
        // Those not drawn again are as they were (their layers already apart): what an outline joins is near it, and drawn
        // again with it.
        Some(mut kept) => {
            let (own, mut cut_so) = cut(mine);
            if m.material_priorities {
                // What meets them has its layers looked at, for the lines between.
                let boxes: Vec<[f64; 4]> = own.iter().map(|(_, r)| geom::ring_box(r, 2.0)).collect();
                let meets = |r: &[P2]| {
                    let b = geom::ring_box(r, 0.0);
                    boxes.iter().any(|a| a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3])
                };
                let beside: std::collections::BTreeSet<Id> = kept.iter().filter(|(_, r)| meets(r)).map(|(id, _)| *id).collect();
                let beside: Vec<(Id, &Element)> = beside.into_iter().filter_map(|id| Some((id, m.elements.get(id)?))).collect();
                cut_so.extend(cut(&beside).1);
            }
            bands = joins::Bands::level(m, cut_so, look.phase());
            kept.extend(own);
            kept.extend(family_columns(mine, shapes));
            kept.sort_by_key(|(id, _)| *id);
            kept
        }
        None => {
            let (mut all, cut_so) = cut(&elements);
            bands = joins::Bands::level(m, cut_so, look.phase());
            let of_families = family_columns(&elements, shapes);
            if !of_families.is_empty() {
                all.extend(of_families);
                all.sort_by_key(|(id, _)| *id);
            }
            all
        }
    };
    d.stage(stage::UNION);
    // What it has drawn so far lies below the cut: the lines to draw again where the cut covers them.
    let show_hidden = !up && resolved.shows_hidden_lines();
    let below = if show_hidden && !outlines.is_empty() { hidden::below(&d) } else { Vec::new() };
    // Poché first, then the outlines over it, but for where walls meet at their joins: only the edge
    // of their union is inked (`cut_edges`). The union is filled first, as one for each colour the
    // view fills them in, so no seam shows where two fills meet.
    // What a link builds is filled apart, for [`Drawing::linked_under`] to put under the project's.
    let (under, own): (Vec<_>, Vec<_>) = outlines.iter().partition(|(id, _)| crate::link::is_linked(*id));
    for (group, owner) in [(under, Some(crate::link::UNION)), (own, None)] {
        d.owner = owner;
        for (color, rings) in cut_unions(
            &look,
            group
                .into_iter()
                .filter(|(id, _)| {
                    !look.no_fill(*id, true) && m.elements.get(*id).is_none_or(|e| m.column_holes_at(e, range.cut).is_empty())
                })
                .map(|(id, o)| (*id, o.clone())),
        ) {
            d.fill(&rings, color);
        }
    }
    // One fill per wall or column: in one even-odd fill, overlapping walls would cancel out.
    d.stage(stage::CUT_FILL);
    for (id, o) in outlines.iter().filter(|(id, _)| drawn(*id) && !look.no_fill(*id, true)) {
        d.drawing(Some(*id));
        d.owner = Some(*id);
        let rings: Vec<_> =
            std::iter::once(o.clone()).chain(m.elements.get(*id).map(|e| m.column_holes_at(e, range.cut)).unwrap_or_default()).collect();
        // `fill` unions same-winding pieces. Subtract holes before filling so the
        // visible material and the pickable material remain the same.
        let pieces = rings.iter().skip(1).fold(vec![o.clone()], |pieces, hole| walls::minus(&pieces, hole));
        if pattern_style(&d, true).is_some() {
            d.fill(&pieces, PAPER);
            override_patterns(&mut d, m, &rings, true, (P2(0.0, 0.0), 0.0));
        } else {
            d.fill(&pieces, POCHE);
        }
    }
    let mut edges = cut_edges(&outlines, 1.0 / d.view.scale, &drawn);
    let past = 3.0 / d.view.scale;
    let gaps = outlines
        .iter()
        .any(|(id, _)| look.no_fill(*id, true))
        .then(|| outline_gaps(m, &elements, &look, range.cut, past, &omitted, d.detail));
    d.stage(stage::CUT_EDGE);
    for (id, runs) in edges.iter_mut().filter(|(id, _)| drawn(*id)) {
        d.drawing(Some(*id));
        if let Some(gaps) = gaps.as_ref().and_then(|gaps| gaps.get(id)) {
            let holes: Vec<_> = gaps.iter().map(Vec::as_slice).collect();
            *runs = runs.iter().flat_map(|run| lines_outside_columns(run, &holes)).collect();
        }
        d.owner = Some(*id);
        for run in runs {
            ink_cut(&mut d, run);
        }
    }
    d.stage(stage::HOLE);
    for (id, _) in outlines.iter().filter(|(id, _)| drawn(*id)) {
        let holes = m.elements.get(*id).map(|e| m.column_holes_at(e, range.cut)).unwrap_or_default();
        d.drawing(Some(*id));
        if !holes.is_empty() {
            d.owner = Some(*id);
            for hole in &holes {
                d.line(hole, Pen::HEAVY, INK, true);
            }
        }
    }
    d.stage(stage::CURTAIN_CUT);
    for wall in &curtains {
        d.drawing(Some(wall.0));
        curtain_plan(&mut d, m, &look, wall, &range, false);
    }
    // A compound wall's layers: each its material's cut pattern where it's wide enough to hold it,
    // else lighter where it isn't the wall's structure; a thin line between each two. A column the plan cuts stands in the wall's
    // way: its poche is solid, so the layers stop at its outline.
    let columns: Vec<&[P2]> = outlines
        .iter()
        .filter(|(id, _)| m.elements.get(*id).is_some_and(|e| e.column().is_some() || matches!(e, Element::Component(_))))
        .map(|(_, o)| o.as_slice())
        .collect();
    d.stage(stage::LAYER);
    // Framed walls' members, drawn once every wall's layers are: a wall that mitres with a framed one would otherwise clear
    // its own structure band over the end of the other's members.
    let mut framed_walls: Vec<(Id, std::sync::Arc<crate::framing::Framing>, Layer)> = Vec::new();
    let mut pairs = if d.detail == Detail::Coarse { Vec::new() } else { bands.pairs(&[]) };
    pairs.retain(|(a, b)| !look.no_fill(*a, true) && !look.no_fill(*b, true));
    let mut joined = joins::Layers::of(&pairs);
    for (&id, e) in all() {
        if bands.has(id) {
            if d.detail != Detail::Coarse && !look.no_fill(id, true) {
                d.drawing(Some(id));
                bands.draw(&mut d, m, id, &mut joined, &look);
            }
            continue;
        }
        if matches!(e, Element::Column(_) | Element::StructuralColumn(_) | Element::Beam(_)) {
            if d.detail == Detail::Coarse || look.no_fill(id, true) || !shown(id) || !shows_finish(&look, e) {
                continue;
            }
            d.drawing(Some(id));
            d.owner = Some(id);
            for band in m.member_bands(id, look.phase()) {
                if look.hides_layer(band.layer.function) {
                    continue;
                }
                let room = band.layer.thickness * d.view.scale;
                for piece in &band.pieces {
                    match piece {
                        crate::member_finish::Piece::Column { ring, bottom, top } => {
                            let c = ring.iter().fold(P2(0.0, 0.0), |a, q| a + *q) * (1.0 / ring.len().max(1) as f64);
                            if bottom.at(c) <= range.cut && range.cut < top.at(c) {
                                cut_layer(&mut d, m, &band.layer, ring, P2(1.0, 0.0), room);
                                match band.status {
                                    crate::model::LayerStatus::Demolished => status_band(&mut d, look.demolished(), ring),
                                    crate::model::LayerStatus::New => status_band(&mut d, look.new_work(), ring),
                                    crate::model::LayerStatus::Existing => {}
                                }
                                d.part(Part::Pattern);
                                d.line(ring, Pen::PROJECTION, INK, true);
                                d.part(Part::Cut);
                            }
                        }
                        crate::member_finish::Piece::Beam { line: g, section, from, to } => {
                            // Only a side band the cut plane passes through: the soffit's
                            // finish is under the beam and the top's over it, neither in
                            // its cut.
                            if matches!(band.side, crate::model::MemberSide::Bottom | crate::model::MemberSide::Top) {
                                continue;
                            }
                            let (a, b) = (P2(g.a[0], g.a[1]), P2(g.b[0], g.b[1]));
                            let way = (b - a).unit();
                            let n = way.perp();
                            let z = g.z_span();
                            if !(z.0 <= range.cut && range.cut < z.1) {
                                continue;
                            }
                            let xs: Vec<f64> = section.iter().map(|q| q.0).collect();
                            let (lo, hi) =
                                (xs.iter().fold(f64::INFINITY, |x, y| x.min(*y)), xs.iter().fold(f64::NEG_INFINITY, |x, y| x.max(*y)));
                            let ring =
                                vec![a + way * *from + n * lo, a + way * *to + n * lo, a + way * *to + n * hi, a + way * *from + n * hi];
                            cut_layer(&mut d, m, &band.layer, &ring, way, room);
                            match band.status {
                                crate::model::LayerStatus::Demolished => status_band(&mut d, look.demolished(), &ring),
                                crate::model::LayerStatus::New => status_band(&mut d, look.new_work(), &ring),
                                crate::model::LayerStatus::Existing => {}
                            }
                            d.part(Part::Pattern);
                            d.line(&ring, Pen::PROJECTION, INK, true);
                            d.part(Part::Cut);
                        }
                        crate::member_finish::Piece::Shaped(solid) => {
                            for ring in crate::member_shape::cut_of(solid, range.cut) {
                                cut_layer(&mut d, m, &band.layer, &ring, P2(1.0, 0.0), room);
                                match band.status {
                                    crate::model::LayerStatus::Demolished => status_band(&mut d, look.demolished(), &ring),
                                    crate::model::LayerStatus::New => status_band(&mut d, look.new_work(), &ring),
                                    crate::model::LayerStatus::Existing => {}
                                }
                                d.part(Part::Pattern);
                                d.line(&ring, Pen::PROJECTION, INK, true);
                                d.part(Part::Cut);
                            }
                        }
                    }
                }
            }
            continue;
        }
        let Element::Wall(w) = e else { continue };
        d.drawing(Some(id));
        let layers = m.wall_layers_at(w, look.phase());
        let statuses = m.wall_layer_statuses_at(w, look.phase());
        if layers.is_empty() || !m.spans(w, range.cut) || !shown(id) || d.detail == Detail::Coarse || look.no_fill(id, true) {
            continue;
        }
        d.owner = Some(id);
        let geometry = walls::layer_geometry_at_in_phase(m, id, index, Some(range.cut), look.phase());
        // The material's pattern lies on the project's axes from its origin, not along the wall: walls of one material
        // show one hatch, running on through their corners.
        let along = P2(1.0, 0.0);
        // A framed wall's structure layer is its members: those the cut plane passes through, and nothing between them.
        let framing = m
            .wall_framing(w)
            .filter(|_| !look.unframed())
            .and_then(|_| crate::framing::wall_omitting(m, id, &|o| omitted.contains(&o)).ok().flatten());
        let framed = framing.as_ref().and_then(|_| crate::framing::structure(m, w)).map(|(k, _)| k);
        // What is stronger than its structure stands in its way, as a column does.
        let mut columns = columns.clone();
        if m.material_priorities
            && let Some(strong) = view3d::weave::strength(m, id, e, crate::framing::structure(m, w).map(|(k, _)| k), look.phase())
        {
            columns.extend(bands.stronger(m, id, strong, look.phase()));
        }
        for (k, layer) in layers.iter().enumerate() {
            let rings = walls::profile::clip(w, range.cut - m.own_base(w), &geometry.band(k));
            let room = layer.thickness * d.view.scale;
            let hidden = look.hides_layer(layer.function);
            if let (Some(f), true) = (&framing, framed == Some(k)) {
                // Its members are Walls > Framing's, whether or not the view shows the layer they stand in.
                if !hidden {
                    d.fill(&outside_columns(rings, &columns), PAPER);
                }
                framed_walls.push((id, std::sync::Arc::clone(f), layer.clone()));
                continue;
            }
            if hidden {
                continue;
            }
            for piece in outside_columns(rings, &columns) {
                cut_layer(&mut d, m, layer, &piece, along, room);
                match statuses.get(k) {
                    Some(crate::model::LayerStatus::Demolished) => demolished_band(&mut d, &look, &piece),
                    Some(crate::model::LayerStatus::New) => new_band(&mut d, &look, &piece),
                    _ => {}
                }
            }
        }
        // The stretches the rooms of this phase cut it into, where a stretch has a
        // composition of its own: its layers' bands over that stretch, from the exterior
        // face in, washed where a layer is new or demolished in this phase. The bands are
        // the stretch's own rectangles; the joins at its ends are the wall's, not
        // re-mitred per stretch.
        if let Some(regions) = crate::room_outline::regions_of(m, &w.outlines, look.phase()) {
            let length = w.start.dist(w.end);
            if length > TOL {
                let dir = (w.end - w.start) * (1.0 / length);
                let (ext, _) = crate::walls::faces_in_phase(m, w, look.phase());
                for region in regions {
                    let Some([from, to]) = region.span else { continue };
                    if !region.has_own() {
                        continue;
                    }
                    let region_layers = crate::room_outline::region_layers(m, e, region, look.phase());
                    let statuses = crate::room_outline::region_statuses(m, e, region, look.phase());
                    let mut inside = 0.0;
                    for (k, layer) in region_layers.iter().enumerate() {
                        let (o0, o1) = (ext - inside, ext - inside - layer.thickness.max(0.0));
                        inside += layer.thickness.max(0.0);
                        if layer.thickness <= 0.0 || look.hides_layer(layer.function) {
                            continue;
                        }
                        let ring = vec![
                            w.start + dir * from + dir.perp() * o0,
                            w.start + dir * to + dir.perp() * o0,
                            w.start + dir * to + dir.perp() * o1,
                            w.start + dir * from + dir.perp() * o1,
                        ];
                        for piece in outside_columns(vec![ring], &columns) {
                            let room = layer.thickness * d.view.scale;
                            cut_layer(&mut d, m, layer, &piece, along, room);
                            match statuses.get(k) {
                                Some(crate::model::LayerStatus::Demolished) => demolished_band(&mut d, &look, &piece),
                                Some(crate::model::LayerStatus::New) => new_band(&mut d, &look, &piece),
                                _ => {}
                            }
                            d.part(Part::Pattern);
                            d.line(&piece, Pen::PROJECTION, INK, true);
                            d.part(Part::Cut);
                        }
                    }
                }
            }
        }
        // The lines between the layers are detail, as the hatching is: a cut's weight is its outline's.
        d.part(Part::Pattern);
        for line in shown_interfaces(&geometry, &layers, &look) {
            for part in lines_outside_columns(line, &columns) {
                d.line(&part, Pen::PROJECTION, INK, false);
            }
        }
        d.part(Part::Cut);
    }
    d.stage(stage::SEAM);
    if !pairs.is_empty() {
        // Those not drawn again have been put with the rest, for the lines of those that are.
        bands.rest(&mut joined);
        for (&id, _) in all() {
            let own: Vec<(Id, Id)> = pairs.iter().filter(|(a, _)| *a == id).copied().collect();
            if !own.is_empty() {
                d.drawing(Some(id));
                joins::seams(&mut d, m, &own, &std::collections::BTreeMap::new(), &joined, look.phase());
            }
        }
    }
    d.stage(stage::MEMBER);
    for (id, f, layer) in &framed_walls {
        d.drawing(Some(*id));
        d.owner = Some(*id);
        members_cut(&mut d, m, f, layer, range.cut, &columns);
        if let Some((_, runs)) = edges.iter().find(|(e, _)| e == id) {
            for run in runs {
                ink_cut(&mut d, run);
            }
        }
    }
    // What the view's Visibility/Graphics says, as its template has it: the subcategories it hides.
    let graphics = crate::graphics::graphics_of(m, key).map_or_else(Default::default, |g| g.resolved(m).into_owned());
    d.stage(stage::INFILL);
    if !omitted.is_empty() {
        let at = crate::graphics::phase_at(m, &graphics);
        for (&id, e) in all() {
            if let Element::Wall(w) = e
                && shown(id)
                && m.spans(w, range.cut)
            {
                d.drawing(Some(id));
                // No element's own: the wall may be in halftone, and what fills it is new.
                d.owner = None;
                let mut outlines = Vec::new();
                for &by in omitted.iter().filter(|by| crate::phasing::taken_down_in(m, **by, at)) {
                    let rings = outside_columns(infill(m, &look, w, id, by, range.cut), &columns);
                    d.fill(&rings, POCHE);
                    outlines.extend(rings.into_iter().map(|ring| (id, ring)));
                }
                for (_, runs) in cut_edges(&outlines, 1.0 / d.view.scale, &|_| true) {
                    for run in runs {
                        d.line(&run, Pen::HEAVY, INK, false);
                    }
                }
            }
        }
    }
    d.stage(stage::OPENING);
    for (&id, e) in all() {
        d.drawing(Some(id));
        // The opening is the wall's: with neither the wall nor the opening shown, there is nothing to leave a gap in.
        if let Element::Door(o) | Element::Window(o) = e
            && !omitted.contains(&id)
            && let Some(w) = m.wall(o.host)
            && m.spans(w, range.cut)
            && (shown(id) || m.elements.id(o.host).is_some_and(shown))
        {
            d.owner = Some(id);
            let paint_gap = m.elements.id(o.host).is_none_or(|id| !look.no_fill(id, true));
            opening(
                &mut d,
                m,
                e,
                o,
                w,
                range.cut,
                (range.depth, range.cut),
                shown(id),
                &|sub| graphics.hides(sub),
                paint_gap,
                look.phase(),
                picks.as_deref_mut(),
            );
            if shown(id) && !up {
                opening_over(&mut d, m, e, o, w, &range, look.phase());
            }
        }
        // A component on one of a wall's faces whose voids cut it (T16b): the wall cleared where the cut plane passes through
        // them, as a door's voids clear it. The hole is the wall's: the component hidden, it is still there.
        if let Element::Wall(w) = e
            && shown(id)
            && m.spans(w, range.cut)
        {
            for (by, voids) in m.hosted_voids(id) {
                if omitted.contains(&by) {
                    continue;
                }
                d.owner = Some(by).filter(|c| shown(*c));
                wall_voids(
                    &mut d,
                    &Axis::of(w),
                    walls::faces_at_in_phase(m, w, Some(range.cut), look.phase()),
                    past,
                    &voids,
                    range.cut,
                    !look.no_fill(id, true),
                );
            }
            // Its vertical reveals notch its faces there, but at Coarse. One along the wall isn't cut into the plan, or a groove
            // at the cut plane's height would step the whole face in from where it is dimensioned to.
            let reveals = plan_reveals(m, id, d.detail, index);
            if !reveals.is_empty() {
                d.owner = Some(id);
                wall_voids(
                    &mut d,
                    &Axis::of(w),
                    walls::faces_at_in_phase(m, w, Some(range.cut), look.phase()),
                    past,
                    &reveals,
                    range.cut,
                    !look.no_fill(id, true),
                );
            }
        }
    }
    d.part(Part::Projection);
    // How the view shows a stair's parts: its subcategories, each hidden or overridden, and the plan display it may set.
    let stair_subs = StairSubs::of(m, key);
    // The roofs seen from above, by the first of them drawn: a higher one hides the pattern of one under it.
    let roof_tops = roof_tops_seen(m, level, &range, |id| shown(id) && !omitted.contains(&id));
    // Rooms > Reference and Site's three origins: off unless the view shows them.
    let (reference, room_label) = (!graphics.hides("roomreference"), !graphics.hides("roomlabel"));
    // Bars seen from above that lie where another was drawn (a column's stirrups, up its height) are drawn once.
    let mut bars_seen: std::collections::HashSet<Vec<(i64, i64)>> = std::collections::HashSet::new();
    // The reference planes' names lettered so far, among every upright plane's trace: one crowded goes elsewhere.
    let mut lettered = Lettered::default();
    for (&id, e) in all().filter(|(id, _)| shown(**id)) {
        if let Element::RefPlane(rp) = e
            && rp.upright()
        {
            let (a, b) = (P2(rp.start[0], rp.start[1]), P2(rp.end[0], rp.end[1]));
            if let Some((a, b)) = crop.map_or(Some((a, b)), |c| c.clip(a, b)) {
                lettered.traces.push((id, d.view.px(a), d.view.px(b)));
            }
        }
    }
    // And what else a name keeps off: the elevation marks, and the outlines the plan draws of its components' forms (a name
    // never lies over a form's lines). Found only where a plane is named, and among every element the plan looks at, drawn
    // again or kept, so a plan drawn again letters its planes as the whole plan does.
    let named = lettered.traces.iter().any(|(id, ..)| matches!(m.elements.get(*id), Some(Element::RefPlane(rp)) if !rp.name.is_empty()));
    if named {
        let (pw, ph) = (d.view.width as f32, d.view.height as f32);
        let seen = |a: (f32, f32), b: (f32, f32)| a.0.max(b.0) >= 0.0 && a.0.min(b.0) <= pw && a.1.max(b.1) >= 0.0 && a.1.min(b.1) <= ph;
        for &(id, e) in elements.iter().filter(|(id, _)| shown(*id)) {
            match e {
                Element::Elevation(v) if marker_in_phase(m, v, &look) && inside(crate::elevation::mark(v)) => {
                    lettered.marks.push(elevation_mark_box(&d.view, m, v, d.k));
                }
                Element::Component(c) => {
                    let Some(candidate) = components.get(&id) else { continue };
                    let ((bottom, top), pieces) = shapes.pieces(candidate, c, component_window, false);
                    if bottom >= range.cut || top <= range.depth && !crate::irrigation::follow::fits(m, c) {
                        continue;
                    }
                    for p in pieces.iter().filter(|p| plan_draws(p, d.detail, range.cut)) {
                        let px: Vec<(f32, f32)> = p.outline.iter().map(|q| d.view.px(*q)).collect();
                        lettered.lines.extend((0..px.len()).map(|i| (px[i], px[(i + 1) % px.len()])).filter(|(a, b)| seen(*a, *b)));
                    }
                }
                _ => {}
            }
        }
    }
    d.stage(stage::HIDDEN);
    hidden::draw(&mut d, m, &look, below, &outlines);
    let mut room_labels = Vec::new();
    d.stage(stage::PROJECTION);
    for (&id, e) in all().filter(|(id, _)| shown(**id)) {
        d.drawing(Some(id));
        d.owner = Some(id);
        match e {
            // An upright reference plane, in every plan, a dashed line along it (cropped as a grid is); one that isn't upright
            // has no line in plan.
            Element::RefPlane(rp) if rp.upright() => {
                let (a, b) = (P2(rp.start[0], rp.start[1]), P2(rp.end[0], rp.end[1]));
                if let Some((a, b)) = crop.map_or(Some((a, b)), |c| c.clip(a, b)) {
                    d.dashed(&[a, b], Pen::FINE, REFERENCE_PLANE, false);
                    plane_name(&mut d, a, b, &rp.name, &mut lettered);
                }
            }
            // Cropped, a grid stops at the crop's edge, with its bubbles there.
            Element::Grid(g) => {
                if let Some((a, b)) = crop.map_or(Some((g.start, g.end)), |c| c.clip(g.start, g.end)) {
                    grid(&mut d, m, g, (a, b), look.grid_heads(id), Some(key));
                }
            }
            // A scope box where the plan cuts between its heights, unless the view hides it (or shows it whatever it cuts).
            Element::ScopeBox(b) if b.drawn_in(Some(key), b.crossed_at(range.cut)) => scope_box(&mut d, b, crop),
            Element::Room(r) if r.level == level && inside(r.point) && !up => {
                // Its region was found for its colour, which is drawn behind the model.
                let (region, redundant) = bounded.remove(&id).unwrap_or_default();
                let area = region.as_ref().map_or_else(
                    || m.language.word(if redundant { msg!("REDUNDANT") } else { msg!("NOT ENCLOSED") }).to_string(),
                    |g| crate::schedule::area_said(m, g.area()),
                );
                // Its reference, as Revit's: a cross from the point it was placed at, out along the diagonals to its boundary
                // (the square an unbounded room covers), the room's own lines, so a click on it picks the room.
                if reference {
                    let square;
                    let (outer, holes): (&[P2], &[Vec<P2>]) = match &region {
                        Some(g) => (&g.outer, &g.holes),
                        None => {
                            square = crate::model::unbounded_square(r.point);
                            (&square, &[])
                        }
                    };
                    let edges = || geom::ring_edges(outer).chain(holes.iter().flat_map(|h| geom::ring_edges(h)));
                    for dir in [P2(1.0, 1.0), P2(-1.0, 1.0), P2(-1.0, -1.0), P2(1.0, -1.0)] {
                        if let Some(end) = geom::ray_hit(r.point, dir, edges()) {
                            d.stroke(vec![d.view.px(r.point), d.view.px(end)], BY_CATEGORY, INK, None, false);
                        }
                    }
                }
                let (x, y) = d.view.px(r.point);
                let from = d.prims.len();
                // A tag of it in this plan says what somebody chose to say of it, so its own label would say it twice; one hidden
                // here was hidden for fewer words. That it has no area is said here alone, whatever its tag says.
                let tags = if room_label { tags_of(m, id, (key, up)) } else { Vec::new() };
                if room_label && tags.is_empty() {
                    d.text(&r.name, (x, y - 16.0), 13.0, INK);
                    d.text(&r.number, (x, y), 10.0, INK);
                    d.text(&area, (x, y + 14.0), 10.0, INK);
                } else if room_label && region.is_none() {
                    // Where the label would say it, or under a tag whose words would lie on it.
                    let over = tags.iter().filter(|(tag, _)| shown(*tag)).map(|(_, t)| tag_box(&d, m, t, &rooms, r.point));
                    let under = under_tags(over, font::width(&area, 10.0) / 2.0, 14.0);
                    d.text(&area, (x, y + under), 10.0, INK);
                }
                d.grow(from, (x, y));
                if let Some(bounds) = text_bounds(&d.prims[from..]) {
                    room_labels.push(bounds);
                }
            }
            // A shaft the plane cuts: its outline, and a cross.
            Element::Shaft(sh) => {
                let (bottom, top) = m.span(sh.level, sh.base_offset, sh.top_level, sh.height);
                if bottom <= range.cut && range.cut < top {
                    shaft(&mut d, &sh.boundary, &sh.openings);
                }
            }
            // Over the cut plane, under the view range's top: its outline, and its tiles.
            Element::Ceiling(c) if up => {
                if ceiling_seen(m, c, &range, look.phase()) {
                    ceiling(
                        &mut d,
                        m,
                        &look,
                        id,
                        c,
                        look.no_fill(id, false),
                        Some(&omitted),
                        Some(&shafts_not_cutting),
                        &mut slab_divisions,
                    );
                }
            }
            // A roof soffit over the cut plane, under the view range's top: its outline, seen from below.
            Element::Soffit(so) if up => {
                if soffit_pen(m, so, &range, true).is_some() {
                    d.drawing(Some(id));
                    d.owner = Some(id);
                    for ring in std::iter::once(&so.boundary).chain(&so.openings) {
                        d.line(ring, BY_CATEGORY, INK, true);
                    }
                }
            }
            _ if up => {}
            // A roof soffit: cut, its outline in the cut pen; under the cut, down to the view depth, its outline seen.
            Element::Soffit(so) => {
                if let Some(pen) = soffit_pen(m, so, &range, false) {
                    d.drawing(Some(id));
                    d.owner = Some(id);
                    for ring in std::iter::once(&so.boundary).chain(&so.openings) {
                        d.line(ring, pen, INK, true);
                    }
                }
            }
            // A mass the plane passes through: its outline, dashed.
            Element::Mass(ms) if m.mass_cut_by(ms, range.cut) => {
                d.dashed(&m.mass_outline(ms, range.cut), BY_CATEGORY_OWN_COLOUR, MASS, true)
            }
            Element::Stair(st) => stair(&mut d, m, st, level, &stair_subs, look.no_fill(id, false)),
            Element::Ramp(r) => {
                if !ramp(&mut d, m, r, level, look.no_fill(id, false)) && ramp_below(&mut d, m, r, &range) {
                    let l = stairs::ramp(m, r);
                    let top =
                        l.runs.iter().map(|run| run.z.0.max(run.z.1)).chain(l.pads.iter().map(|p| p.z)).fold(f64::NEG_INFINITY, f64::max);
                    if range.under(top) {
                        underlay.insert(id);
                    }
                }
            }
            // A railing of this level, the one below or the one above, as its type's plan says; another level's the plan
            // sees from above, in projection or in its underlay, as its plan below says.
            Element::Railing(rl) => {
                if !railing(&mut d, m, rl, m.level_of(e), level, range.cut, &stair_subs.railing, false) {
                    let z = stairs::railing(m, rl)
                        .into_iter()
                        .map(|(_, z)| z)
                        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), z| (lo.min(z), hi.max(z)));
                    if matches!(range.zone(z.0, z.1), Some(Zone::Projection | Zone::Underlay)) {
                        if range.under(z.1) {
                            underlay.insert(id);
                        }
                        railing(&mut d, m, rl, m.level_of(e), level, range.cut, &stair_subs.railing, true);
                    }
                }
            }
            Element::PropertyLine(pl) if pl.level == level => {
                property_outline(&mut d, pl);
                if !resolved.hides(crate::site::limits::BUILDABLE) {
                    d.sub(Some(crate::site::limits::BUILDABLE));
                    let l = crate::site::limits::of(m, pl);
                    for r in crate::site::limits::buildable(&pl.points, &l.setbacks) {
                        for ring in std::iter::once(&r.outer).chain(&r.holes) {
                            let px = ring.iter().map(|p| d.view.px(*p)).collect();
                            let dash = d.dash(&DASHED);
                            d.stroke(px, BY_CATEGORY, INK, dash, true);
                        }
                    }
                    d.sub(None);
                }
            }
            Element::PlantingArea(crate::model::PlantingArea { level: on, .. }) | Element::Hedge(crate::model::Hedge { level: on, .. })
                if *on == level =>
            {
                bed(&mut d, m, id, e, &|sub| resolved.hides(sub), resolved.season);
            }
            Element::Creeper(x) if x.level == level => creeper(&mut d, m, id, x),
            // A framing member: its section where the cut plane passes through it, else what it covers in plan. A materialized
            // member is a real beam, so its outline is solid: the dashed line in a plan is a framing system's contour, not its
            // members.
            Element::FramingMember(mb) => {
                let cut = mb.cut_at(range.cut);
                if cut.len() >= 3 {
                    // A light fill makes its section pickable inside a wall's poché, which a line alone would not.
                    d.fill(std::slice::from_ref(&cut), PAPER);
                    d.line(&cut, BY_CATEGORY, INK, true);
                } else {
                    let hull = mb.footprint();
                    if hull.len() >= 3 {
                        // Whatever a plan shows of a member is a solid line: the dashed line is a framing system's contour, not
                        // its members.
                        d.line(&hull, BY_CATEGORY, INK, true);
                    }
                }
            }
            // A framing system has no body of its own: its dashed contour says where it is, even when it is empty, on the plans
            // of the level it lies at, where it has one.
            Element::FramingSystem(sys) if m.level_of(e).is_none_or(|l| l == level) => {
                let (ring, closed) = system_outline(m, sys, index);
                if ring.len() >= 2 {
                    d.dashed(&ring, Pen::MEDIUM, INK, closed);
                }
                for hole in &sys.holes {
                    if hole.len() >= 2 {
                        d.dashed(hole, Pen::MEDIUM, INK, true);
                    }
                }
                // Its own origin, a small faint cross: annotation-sized, not a line of its contour, and picked with it.
                if let Some(origin) = system_origin(sys) {
                    let (x, y) = d.view.px(origin);
                    let from = d.prims.len();
                    let arm = 4.0;
                    d.stroke(vec![(x - arm, y), (x + arm, y)], Pen::HAIRLINE, FAINT, None, false);
                    d.stroke(vec![(x, y - arm), (x, y + arm)], Pen::HAIRLINE, FAINT, None, false);
                    d.grow(from, (x, y));
                }
            }
            // A room separation line: a thin line, on its own level's plan only.
            Element::RoomSeparator(rs) if rs.level == level => {
                let pts = vec![d.view.px(rs.start), d.view.px(rs.end)];
                d.stroke(pts, BY_CATEGORY, INK, None, false);
            }
            Element::Roof(r) if r.level == level => {
                roof(&mut d, m, id, r, look.no_fill(id, false), (Some(&omitted), Some(&shafts_not_cutting)), &roof_tops);
                // Framed, its members' outlines, dashed, where the plan shows Roofs > Framing Lines.
                if rafter_lines
                    && m.roof_framing(r).is_some()
                    && let Ok(Some(framing)) = crate::framing::roof::roof(m, id)
                {
                    for member in &framing.members {
                        let sub = crate::graphics::framing_line_of(true, member.role);
                        if resolved.hides(sub) {
                            continue;
                        }
                        d.sub(Some(sub));
                        d.line(&framing.ring(member), BY_CATEGORY, INK, true);
                    }
                    d.sub(None);
                }
            }
            // Overhead, from below: its edges, round its courtyards too, dashed, while its eaves are under
            // the view range's top. Under the cut plane, another level's roof is seen from above, as a roof is on its own
            // level's plan: in projection down to the bottom, past it in the underlay.
            Element::Roof(r) => {
                let (seen, eave, ridge) = roof_zone(m, id, &range);
                if seen {
                    if range.under(ridge) {
                        underlay.insert(id);
                    }
                    roof(&mut d, m, id, r, look.no_fill(id, false), (Some(&omitted), Some(&shafts_not_cutting)), &roof_tops);
                } else if range.cut < eave && eave <= range.top {
                    for ring in std::iter::once(&m.roof_outline(r)).chain(&r.courtyards) {
                        let runs = crate::dormer_cut::broken_edge(r, ring);
                        let closed = runs.is_none();
                        for run in runs.unwrap_or_else(|| vec![ring.clone()]) {
                            let pts = run.iter().map(|p| d.view.px(*p)).collect();
                            let dash = d.dash(&DASHED);
                            d.stroke(pts, BY_CATEGORY, INK, dash, closed);
                        }
                    }
                }
            }
            // A reinforcing bar of this level: solid where the cut plane is over its lowest point, dashed over the plane and under
            // the view range's top.
            Element::Rebar(rb) if m.level_of(e) == Some(level) => {
                let base = m.elevation(level);
                let lo = rb.path.iter().map(|p| base + p[2]).fold(f64::INFINITY, f64::min);
                if lo <= range.cut {
                    bar_in_plan(&mut d, rb, false, &mut bars_seen);
                } else if lo <= range.top {
                    bar_in_plan(&mut d, rb, true, &mut bars_seen);
                }
            }
            // Overhead too: a run over the cut plane and under the view range's top, dashed.
            crate::model::run_arm!(_) => {
                if !matches!(e, Element::Curb(_))
                    && crate::routing::preference::routed(e).is_none()
                    && m.run_geom(e).is_some_and(|g| range.cut < g.z_span().0 && g.z_span().0 <= range.top)
                {
                    match crate::runs::one_line(m, e, d.detail) {
                        Some(line) => d.dashed(&line, BY_CATEGORY, INK, false),
                        None => d.dashed(&crate::runs::outline_in(m, id, index), BY_CATEGORY, INK, true),
                    }
                }
            }
            _ => {}
        }
    }
    // Where stormwater runs on the ground this plan shows, where the view asks for it.
    if let Some(flow) = resolved.flow.filter(|f| f.any() && !up) {
        stormwater(&mut d, m, &flow, crate::graphics::scale_of(m, key), &shown, &|sub| resolved.hides(sub));
    }
    // A sloped pipe's arrow and its slope, where the plan sees the pipe.
    if !up && !resolved.hides("pipeslope") && !resolved.hides("pipe") {
        let pipes: Vec<Id> = all()
            .filter(|(id, e)| shown(**id) && e.category() == "pipe" && e.run().is_some_and(|r| r.slope_arrow))
            .filter(|(_, e)| m.run_geom(e).is_some_and(|g| range.depth < g.z_span().1 && g.z_span().0 <= range.cut))
            .map(|(id, _)| *id)
            .collect();
        pipe_slopes(&mut d, m, &pipes, crate::graphics::scale_of(m, key));
    }
    // A slab the edit did not touch may still cover a member drawn again. Use every visible slab, even on a partial draw.
    if !up {
        let mut covers = under_roofs::Covers::new(m, &elements, |id| shown(id) && roof_from_above(&range, m.roof_heights(id)));
        d.mark();
        if d.stages.iter().any(|s| matches!(*s, stage::SEEN | stage::RUN_LINE | stage::COMPONENT | stage::PROJECTION)) {
            for &(id, e) in &elements {
                if let Element::Floor(f) = e
                    && shown(id)
                    && !look.no_fill(id, false)
                {
                    covers.add_floor(id, f, &range, look.phase(), &shafts_not_cutting, &omitted);
                }
            }
        }
        covers.hide(&mut d, show_hidden);
    }
    // A name slid in along its own trace cuts it, as an elevation's names do; one beside it leaves it whole.
    cut_traces(&mut d, &lettered.on_trace);
    // The valve boxes, opaque, and their valves on them: a symbol of its own size on paper, not a drawing of what is in the box.
    for (stage, ids) in [stage::BOX, stage::BOXED].into_iter().zip(&boxed) {
        d.stage(stage);
        for &id in ids {
            let Some(Element::Component(c)) = m.elements.get(id) else { continue };
            d.drawing(Some(id));
            d.owner = Some(id);
            if let Some(shown) = crate::irrigation::symbol::of_component(m, c, crate::graphics::scale_of(m, key)) {
                plant_marks(&mut d, m, shown, None, &|s| resolved.hides(s), false, None);
            }
        }
    }
    // Property text waits for room bounds, independent of element creation order. Hidden,
    // other-level and cropped-out room tags never take space here.
    room_labels.sort_by(|a, b| b[3].total_cmp(&a[3]));
    d.stage(stage::PROPERTY);
    for (&id, e) in all().filter(|_| !up).filter(|(id, _)| shown(**id)) {
        if let Element::PropertyLine(pl) = e
            && pl.level == level
        {
            whole = true;
            d.drawing(Some(id));
            d.owner = Some(id);
            if pl.label && !resolved.hides(crate::site::limits::LABEL) {
                d.sub(Some(crate::site::limits::LABEL));
                property_label(&mut d, m, pl, &room_labels);
                d.sub(None);
            }
        }
    }
    // The images drawn in front of the model.
    d.stage(stage::FRONT);
    if !up && under_again {
        images(&mut d, m, key, level, &look, true);
    }
    if model_only {
        return Raw { d, underlay, elements: Vec::new(), outlines, edges, rooms: room_boxes, coloured: coloured_rooms, whole };
    }
    // Drawn again, a filled region keeps the ink of the model's whole layer under it: the layer put together first.
    let region_again =
        only.is_some() && !up && all().any(|(id, e)| matches!(e, Element::FilledRegion(_)) && shown(*id) && m.annotation_in(e, key, up));
    if region_again {
        match base {
            Some(base) => whole |= again::splice(base, &mut d, stage::REGION, true).is_none(),
            None => whole = true,
        }
    }
    d.model_under_regions(None);
    // Regions replace model backgrounds; non-masking ones retain the visible model foreground.
    d.stage(stage::REGION);
    // A view whose detail elements were arranged (`draw_order.rs`) draws them all here, bottom first, each over those below
    // it; one never arranged draws its regions here and the rest with the annotation, as it always has.
    let mine_here = || all().filter(|(id, _)| shown(**id)).filter(|(_, e)| m.annotation_in(e, key, up)).map(|(id, e)| (*id, e));
    let arranged = crate::draw_order::arranged(m, mine_here());
    if arranged {
        // What an edit reaches through the order isn't a box near it: the plan is drawn again whole.
        whole = true;
        let stack = crate::draw_order::sort(m, mine_here());
        for (id, e) in stack.iter().flat_map(|(id, e)| crate::draw_order::drawn(m, *id, e)).filter(|(id, _)| shown(*id)) {
            d.drawing(Some(id));
            d.owner = Some(id);
            match e {
                Element::FilledRegion(r) => filled_region(&mut d, m, r),
                Element::DetailLine(l) => detail_line(&mut d, m, l),
                Element::RepeatingDetail(r) => detail_members(&mut d, m, &r.members(m), false),
                Element::Annotation(a) if noted.takes(a.at) => annotation_symbol(&mut d, m, a, false),
                _ => {}
            }
        }
    } else {
        for (&id, e) in all().filter(|(id, _)| shown(**id)) {
            if let Element::FilledRegion(r) = e
                && m.annotation_in(e, key, up)
            {
                d.drawing(Some(id));
                d.owner = Some(id);
                filled_region(&mut d, m, r);
            }
        }
    }
    // Site's three origins, where the view shows them.
    d.stage(stage::ORIGIN);
    origin_marks(&mut d, m, |c| !graphics.hides(c), |q: [f64; 3]| Some(P2(q[0], q[1])).filter(|p| inside(*p)));
    // Annotation last, over the model; a section or elevation naming no phase shows on every plan, one set
    // to a phase only in that phase's plans. A floor plan's annotation is its own,
    // and its ceiling plan's is the ceiling plan's.
    d.stage(stage::ANNOTATION);
    for (&id, e) in all().filter(|(id, _)| shown(**id)) {
        if arranged && crate::draw_order::stacked(m, e).is_some() && m.annotation_in(e, key, up) {
            continue;
        }
        d.drawing(Some(id));
        d.owner = Some(id);
        match e {
            // An area plan's lines, over the building, and each area's name over what it covers, in the size of a room's.
            Element::AreaLine(l) if l.level == level && area_set == Some(l.set.as_str()) => {
                d.line(&l.curve.points(), BY_CATEGORY, INK, false);
            }
            Element::Area(a) if measured.contains_key(&id) && inside(a.label.unwrap_or(a.point)) => {
                let covers = match measured.get(&id) {
                    Some(Ok(mm2)) => crate::areas::shown(m, *mm2),
                    Some(Err(crate::model::Unbound::Shared(_))) => m.language.word(msg!("REDUNDANT")).to_string(),
                    _ => crate::areas::open_word(m),
                };
                let (x, y) = d.view.px(a.label.unwrap_or(a.point));
                let from = d.prims.len();
                let [name, number] = AREA_LABEL;
                // A tag of it takes its label's place, as a room's does. That it has no area is said here, whatever its tag says.
                let tags = tags_of(m, id, (key, up));
                if tags.is_empty() {
                    d.text(&a.name, (x, y + name.0), name.1, INK);
                    d.text(&covers, (x, y + number.0), number.1, INK);
                } else if !matches!(measured.get(&id), Some(Ok(_))) {
                    let at = a.label.unwrap_or(a.point);
                    let over = tags.iter().filter(|(tag, _)| shown(*tag)).map(|(_, t)| tag_box(&d, m, t, &rooms, at));
                    let under = under_tags(over, font::width(&covers, number.1) / 2.0, number.0);
                    d.text(&covers, (x, y + under), number.1, INK);
                }
                d.grow(from, (x, y));
            }
            Element::Dimension(dm) if m.annotation_in(e, key, up) && noted.dimension(m, dm) => dimension(&mut d, m, dm),
            Element::Tag(t) if plan_letters(m, (key, up), &look, &noted, (e, t)) => {
                let (from, notes) = (d.prims.len(), d.notes.len());
                tag(&mut d, m, t, &rooms, false);
                // Taken from [`TAG_REACH`] past the rest: kept where what it draws comes that near.
                if near.is_some_and(|near| !d.meets(from, near)) {
                    d.cut_back(from);
                    d.notes.truncate(notes);
                }
            }
            // A circuit, on the plan of its board's level, which is none of an annotation's own views.
            Element::Circuit(c) if !up && m.level_of(e) == Some(level) => circuit_mark(&mut d, m, c),
            Element::Text(n) if m.annotation_in(e, key, up) && noted.takes(n.at) && opaque_note(m, e).is_none() => note(&mut d, m, n),
            Element::Annotation(a) if m.annotation_in(e, key, up) && noted.takes(a.at) => annotation_symbol(&mut d, m, a, false),
            Element::Table(t) if m.annotation_in(e, key, up) && noted.takes(t.at) => table::draw(&mut d, m, t),
            Element::GraphicLegend(g) if m.annotation_in(e, key, up) && noted.takes(g.at) => table::draw_graphic_legend(&mut d, m, g),
            Element::DetailLine(l) if m.annotation_in(e, key, up) => detail_line(&mut d, m, l),
            Element::RepeatingDetail(r) if m.annotation_in(e, key, up) => detail_members(&mut d, m, &r.members(m), false),
            Element::Spot(sp) if sp.slope && m.annotation_in(e, key, up) && noted.takes(sp.at) => {
                slope_mark(&mut d, sp.at, m.spot_slope(sp))
            }
            Element::Spot(sp) if sp.coordinate && m.annotation_in(e, key, up) && noted.takes(sp.at) => {
                spots::spot_coordinate(&mut d, m, sp)
            }
            Element::Spot(sp) if m.annotation_in(e, key, up) && noted.takes(sp.at) => spot_mark(&mut d, m, sp, view.px(sp.at), sp.at),
            Element::NorthArrow(n) if m.annotation_in(e, key, up) && noted.takes(n.at) => north_arrow(&mut d, m, n.at),
            // A section's line is cropped as a line is.
            Element::Section(v) if marker_in_phase(m, v, &look) => section_mark(&mut d, m, id, v, Some(key)),
            Element::Elevation(v) if marker_in_phase(m, v, &look) && inside(crate::elevation::mark(v)) => {
                elevation_mark(&mut d, m, v, Some(key))
            }
            // A callout's boundary and mark, in the plan they are fragments of.
            Element::DetailView(v) if m.same(v.parent, key) => {
                detail_boundary(&mut d, v);
                if inside(v.middle()) {
                    detail_mark(&mut d, m, id, v);
                }
            }
            // A camera stands on its level's plan: a symbol at its eye, and a line to what it looks at.
            Element::View3D(v) if !up && v.camera.is_some_and(|c| m.camera_level(c.eye[2]) == m.elements.id(level)) => {
                camera_mark(&mut d, v)
            }
            _ => {}
        }
    }
    d.stage(stage::OPAQUE_NOTE);
    for (&id, e) in all().filter(|(id, _)| shown(**id)) {
        if let Some(n) = opaque_note(m, e)
            && m.annotation_in(e, key, up)
            && noted.takes(n.at)
        {
            d.drawing(Some(id));
            d.owner = Some(id);
            note(&mut d, m, n);
        }
    }
    d.stage(0);
    d.owner = None;
    whole |= !d.notes.is_empty();
    Raw {
        d,
        underlay,
        elements: elements.iter().map(|(id, _)| *id).collect(),
        outlines,
        edges,
        rooms: room_boxes,
        coloured: coloured_rooms,
        whole,
    }
}

/// The range plan `key` of `level` shows, or `up`, its ceiling plan: which looks up from its own cut, whatever box its floor plan
/// follows.
pub(crate) fn plan_range_of(m: &Model, key: Guid, level: Guid, up: bool) -> PlanRange {
    let mut range = if up { m.plan_range(key) } else { m.shown_range(key) };
    if up {
        range.cut = m.elevation(level) + CEILING_CUT;
        range.top = range.top.max(range.cut);
    }
    range
}

/// A plan's draw finished: cropped, its pens and overrides set, its underlay lightened, and titled where it says.
pub(crate) fn plan_finish(
    m: &Model,
    key: Guid,
    up: bool,
    titled: bool,
    mut d: Drawing,
    underlay: &std::collections::BTreeSet<Id>,
) -> Drawing {
    let view = d.view;
    let look = Look::of(m, key);
    let crop = Crop::of(m, key).filter(|_| !up);
    // Grids stop at the crop's edge on their own, and annotation is whole or not there: the rest is cut. Turned with its scope
    // box, the plan is turned on screen as much, so its corners stand square there too.
    if let Some(c) = crop {
        let px = c.corners().map(|p| d.view.px(p));
        let lo = px.iter().fold((f32::INFINITY, f32::INFINITY), |a, p| (a.0.min(p.0), a.1.min(p.1)));
        let hi = px.iter().fold((f32::NEG_INFINITY, f32::NEG_INFINITY), |a, p| (a.0.max(p.0), a.1.max(p.1)));
        d.crop(lo, hi, |o| {
            o.and_then(|id| m.elements.get(id)).is_some_and(|e| {
                matches!(
                    e,
                    Element::Grid(_)
                        | Element::Room(_)
                        | Element::Area(_)
                        | Element::Dimension(_)
                        | Element::Tag(_)
                        | Element::Circuit(_)
                        | Element::Text(_)
                        | Element::Annotation(_)
                        | Element::Table(_)
                        | Element::GraphicLegend(_)
                        | Element::Spot(_)
                        | Element::NorthArrow(_)
                        | Element::Elevation(_)
                )
            })
        });
    }
    d.owner = None;
    d.by_category(&m.line_patterns, |o, sub| style_of(m, o, sub));
    system_colours(&mut d, m);
    look.dress(&mut d);
    if let Some(g) = crate::graphics::graphics_of(m, key) {
        linework(&mut d, m, &g.linework);
    }
    d.fade_owned(underlay, look.fade());
    d.weigh(|o| annotates(m, o));
    let ids = revision_clouds::targets(m, key);
    if m.has_element_clouds() {
        let crop = revision_clouds::crop(m, key, d.view);
        let mut bounds = revision_clouds::Bounds::new();
        if !ids.is_empty() {
            revision_clouds::drawn(&mut bounds, &d, crop, |id| ids.contains(&id));
        }
        revision_clouds::append_2d(&mut d, m, key, &bounds, crop, up);
    }
    if titled {
        let mut title = m.view_name(key).map_or_else(String::new, str::to_string);
        if up {
            title = format!("{title} ({})", m.language.word("Ceiling Plan"));
        }
        let at = (24.0 + font::width(&title, 16.0) / 2.0, view.height as f32 - 26.0);
        d.text_turned(&title, at, 16.0, 0.0, INK);
    }
    // What a plan drawn again needs is kept with the draw before it is finished.
    d.stages = Vec::new();
    d.drawers = Vec::new();
    d
}

/// Whether element `e`, its lowest point at `bottom`, is one a plan of range `r` shows over its cut plane: of a category it
/// shows there (casework, generic models), all of it over the cut and some under the top.
fn over_cut(m: &Model, e: &Element, r: &PlanRange, bottom: f64) -> bool {
    r.cut < bottom && bottom < r.top - TOL && crate::view_range::shown_over_cut(crate::graphics::category_of(m, e))
}

/// A door or a window all of it over a plan's cut plane and under its top, in a wall the plane cuts: seen from below, its
/// jambs across the wall and a line along it between them, in projection; the wall isn't opened.
fn opening_over(d: &mut Drawing, m: &Model, e: &Element, o: &Opening, w: &Wall, r: &PlanRange, phase: Option<&str>) {
    let Some(h) = walls::hole_in_phase(m, w, e, o, phase) else { return };
    // One standing right on the top is the floor above's.
    if !(r.cut < h.bottom && h.bottom < r.top - TOL) {
        return;
    }
    let (axis, (ext, int)) = (Axis::of(w), walls::faces_in_phase(m, w, phase));
    let part = d.part;
    d.part(Part::Projection);
    for s in [h.s0, h.s1] {
        d.line(&[axis.at(s, int), axis.at(s, ext)], BY_CATEGORY, INK, false);
    }
    d.line(&axis.points(h.s0, h.s1, (ext + int) / 2.0), BY_CATEGORY, INK, false);
    d.part(part);
}

/// How low a soffit's underside and how high its top reach, mm.
fn soffit_span(m: &Model, so: &crate::soffit::Soffit) -> (f64, f64) {
    m.soffit_slabs(so).iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), (face, rise)| {
        face.iter().fold((lo, hi), |(lo, hi), q| (lo.min(q[2]), hi.max(q[2] + rise)))
    })
}

/// The pen a plan of range `r` (or `up`, a ceiling plan) draws soffit `so`'s outline in: none where it is out of the range.
fn soffit_pen(m: &Model, so: &crate::soffit::Soffit, r: &PlanRange, up: bool) -> Option<Pen> {
    let (lo, hi) = soffit_span(m, so);
    if up {
        (r.cut < hi && lo <= r.top).then_some(BY_CATEGORY)
    } else if lo < r.cut && r.cut < hi {
        Some(Pen::CUT)
    } else {
        (hi <= r.cut && hi > r.depth).then_some(BY_CATEGORY)
    }
}

/// Whether plan `key` (or `up`, its ceiling plan) has soffit `so` in its view range. A soffit under an eave is most often over
/// the floor plan's cut.
pub fn soffit_in_range(m: &Model, key: Guid, so: &crate::soffit::Soffit, up: bool) -> bool {
    let level = m.plan_level(key).map(|id| m.guid(id));
    level.is_some_and(|level| soffit_pen(m, so, &plan_range_of(m, key, level, up), up).is_some())
}

/// Whether a plan of range `r` sees toposolid `t` of another level from above: none, where it doesn't; else whether it is in
/// the underlay.
fn toposolid_seen(m: &Model, t: &crate::model::Toposolid, r: &PlanRange) -> Option<bool> {
    toposolid_zone(m, t, r).map(|zone| zone == Zone::Underlay)
}

/// Where toposolid `t` of another level stands in a plan of range `r`, when the plan draws it: under its cut plane (seen
/// from above, or in the underlay), or cut by it.
fn toposolid_zone(m: &Model, t: &crate::model::Toposolid, r: &PlanRange) -> Option<Zone> {
    let (lo, hi) = m.toposolid_range(t);
    match r.zone(lo, hi)? {
        Zone::Above => None,
        zone => Some(zone),
    }
}

/// A family's plan marks, in the model's axes, each in its symbol's colour (none, ink): its fills first, under the
/// rest, as a drafting filled region's patterns are drawn (`fill_pattern`); then its lines in their line styles (none, the
/// category's pen), its lettering in the category's pen, its dots solid. A view's override of the element or its subcategory
/// that sets a colour recolours them all ([`crate::graphics::Look::dress`]), a symbol's colour included, and halftone
/// fades them.
fn marks(d: &mut Drawing, m: &Model, marks: &[(crate::family::Mark, Option<[u8; 3]>)]) {
    use crate::family::Mark;
    let ink = |c: &Option<[u8; 3]>| c.map_or(INK, |[r, g, b]| Rgb(r, g, b));
    for (mark, color) in marks {
        if let Mark::Fill { shape, type_name, pattern, style, origin, x } = mark {
            let look = (type_name.as_deref(), pattern.as_deref(), style.as_deref());
            fill_mark(d, m, shape, look, (*origin, *x), *color);
        }
    }
    for (mark, color) in marks {
        // A symbol given a colour keeps it, whatever it is: its lines say so, as their mark, not by their colour.
        let (ink, pen) = (ink(color), if color.is_some() { BY_CATEGORY_OWN_COLOUR } else { BY_CATEGORY });
        match mark {
            Mark::Fill { .. } => {}
            // In its symbol's line style, under the symbol's own colour; with none, or one the project doesn't have, the category's.
            Mark::Line { pts, style } => match style.as_deref().and_then(|n| m.line_styles.get(n)) {
                Some(st) => {
                    let mut st = st.clone();
                    st.color = color.unwrap_or(st.color);
                    d.styled(m, &st, pts.iter().map(|p| d.view.px(*p)).collect(), false);
                }
                None => d.line(pts, pen, ink, false),
            },
            Mark::Label { at, height, text, align } => {
                for line in crate::family::lettering(text, *at, *height, *align) {
                    d.line(&line, pen, ink, false);
                }
            }
            Mark::Dot { centre, radius } => {
                const SIDES: usize = 24;
                let ring = (0..SIDES)
                    .map(|k| {
                        let (s, c) = (std::f64::consts::TAU * k as f64 / SIDES as f64).sin_cos();
                        P2(centre.0 + radius * c, centre.1 + radius * s)
                    })
                    .collect::<Vec<_>>();
                d.fill(&[ring], ink);
            }
        }
    }
}

/// Family marks each in its subcategory, which the view may hide (`hides`: Doors > Opening, a family's own) or draw its own
/// way; their fills first, under every line of them.
fn tagged_marks(d: &mut Drawing, m: &Model, tagged: Vec<crate::family::Tagged>, hides: &dyn Fn(&str) -> bool) {
    let shown = tagged.into_iter().filter(|(_, sub, _)| !sub.is_some_and(hides));
    let (fills, rest): (Vec<_>, Vec<_>) = shown.partition(|(k, ..)| matches!(k, crate::family::Mark::Fill { .. }));
    for (mark, sub, color) in fills.into_iter().chain(rest) {
        d.sub(sub);
        marks(d, m, &[(mark, color)]);
    }
    d.sub(None);
}

/// A plant's plan symbol `plant`: each mark of a subcategory `hides` does not hide, a line in line style `style` where
/// the project has it (else the category's lines, said once), and with `dense` the trunk's mark alone.
fn plant_marks(
    d: &mut Drawing,
    m: &Model,
    plant: Vec<crate::family::Tagged>,
    style: Option<&str>,
    hides: &dyn Fn(&str) -> bool,
    dense: bool,
    bloom: Option<(Rgb, P2, f64)>,
) {
    use crate::plants::symbol;
    // In bloom in the view's season: a pale round of its flowers' colour, as wide as its canopy, under its symbol.
    if let Some((color, at, spread)) = bloom.filter(|_| !dense && !hides(symbol::CANOPY)) {
        d.sub(Some(symbol::CANOPY));
        let spread = 0.94 * spread;
        let ring: Vec<P2> = (0..48)
            .map(|i| {
                let (sin, cos) = (f64::from(i) * std::f64::consts::TAU / 48.0).sin_cos();
                P2(at.0 + spread / 2.0 * cos, at.1 + spread / 2.0 * sin)
            })
            .collect();
        d.fill(&[ring], crate::site::season::pale(color));
    }
    let st = style.and_then(|n| m.line_styles.get(n));
    if let Some(n) = style.filter(|_| st.is_none()) {
        note_once(d, format!("a plant type's line style `{n}` is no line style of the project's: its lines are drawn as Planting's"));
    }
    for (mark, sub, color) in plant {
        if sub.is_some_and(hides) || (dense && sub == Some(symbol::CANOPY)) {
            continue;
        }
        d.sub(sub);
        match (&mark, st) {
            (crate::family::Mark::Line { pts, .. }, Some(st)) => {
                let px: Vec<(f32, f32)> = pts.iter().map(|p| d.view.px(*p)).collect();
                d.styled(m, st, px, false);
            }
            _ => marks(d, m, &[(mark, color)]),
        }
    }
    d.sub(None);
}

/// Creeper `id`, `x`, in its level's plan: its leaves as they lie seen from above, and its edge dashed.
fn creeper(d: &mut Drawing, m: &Model, id: Id, x: &crate::site::creeper::Creeper) {
    let color = crate::site::creeper::tones(m, x).0[1];
    let leaves = crate::site::creeper::mesh(m, id, false).0;
    d.fill(&leaves.iter().map(|t| t.iter().map(|p| P2(p[0], p[1])).collect()).collect::<Vec<Vec<P2>>>(), color);
    for ring in x.plan(m) {
        d.dashed(&ring, BY_CATEGORY, INK, true);
    }
}

/// A planting area or a hedge, `e`, in its level's plan: the area's edge dashed or the hedge's line, and each of its plants its type's symbol where it stands, as a
/// placed plant's is drawn; an area of more than [`crate::site::planting::MAX_OUTLINES`] plants draws them all as
/// circles, and one of more than [`crate::site::planting::MAX_CIRCLES`] each plant's middle mark alone.
fn bed(d: &mut Drawing, m: &Model, id: Id, e: &Element, hides: &dyn Fn(&str) -> bool, season: Option<u8>) {
    use crate::plants::{generic, symbol};
    let Some(a) = crate::site::planting::Bed::of(e) else { return };
    match e {
        Element::PlantingArea(a) => d.dashed(&a.boundary, BY_CATEGORY, INK, true),
        Element::Hedge(h) => d.dashed(&h.line, BY_CATEGORY, INK, false),
        _ => {}
    }
    let places = &a.places;
    let own = m.guid(id);
    let dense = places.len() > crate::site::planting::MAX_CIRCLES;
    let many = places.len() > crate::site::planting::MAX_OUTLINES;
    // Each plant of the mix: its symbol, how wide, how thick its trunk, its line style, its flowers in the view's season.
    type Look<'a> = (&'static str, f64, f64, Option<&'a str>, Option<Rgb>);
    let kinds: Vec<Option<Look>> = a
        .mix
        .iter()
        .map(|s| {
            let f = m.families.get(&s.family)?;
            let (height, spread) = crate::site::planting::size(m, a.level, s)?;
            let symbol = if many || !generic::draws(f) { symbol::SYMBOLS[0] } else { generic::plan_symbol(f, &s.type_name) };
            let trunk = generic::model_said(f, &s.type_name).and_then(|(_, g)| g.trunk).map_or(0.0, |(_, r)| 2.0 * r * height);
            let spread = if generic::grows(f) { generic::bucket(spread) } else { 500.0 };
            let bloom = season.and_then(|month| crate::site::season::flower(m, f, &s.type_name, month));
            Some((symbol, spread, trunk, generic::line_style(f, &s.type_name), bloom))
        })
        .collect();
    for (i, place) in places.iter().enumerate() {
        let Some(Some((symbol, spread, trunk, style, bloom))) = kinds.get(place.of) else { continue };
        let seed = crate::site::planting::seed_of(own, i).as_u128();
        let (sin, cos) = place.angle.to_radians().sin_cos();
        let put = |q: P2| P2(place.at.0 + q.0 * cos - q.1 * sin, place.at.1 + q.0 * sin + q.1 * cos);
        let plant: Vec<crate::family::Tagged> = symbol::marks(symbol, *spread, *trunk, (seed ^ (seed >> 64)) as u64)
            .into_iter()
            .map(|(k, sub, c)| (k.map(put), sub, c))
            .collect();
        plant_marks(d, m, plant, *style, hides, dense, bloom.map(|c| (c, place.at, *spread)));
    }
}

/// A component's Filled or Masking Region, as a drafting filled region is filled ([`paint_regions`]): with its type, its
/// symbol's colour over the type's; or, an older symbol's, with the single pattern it names (none, solid) in its colour.
/// Its boundary is drawn as its symbol's lines are, in the category's pen, where it names a line style.
fn fill_mark(
    d: &mut Drawing,
    m: &Model,
    shape: &crate::family::FillShape,
    (type_name, pattern, style): (Option<&str>, Option<&str>, Option<&str>),
    (origin, x): (P2, P2),
    color: Option<[u8; 3]>,
) {
    let solid = crate::fills::FillPattern::default();
    let ink = color.map_or(INK, |[r, g, b]| Rgb(r, g, b));
    let t = type_name.and_then(|name| m.region_types.get(name));
    let layers = match t {
        Some(t) => region_layers(m, t, color, None),
        None => {
            let p = pattern.map_or(&solid, |name| {
                m.fill_patterns.get(name).unwrap_or_else(|| {
                    note_once(
                        d,
                        format!("a family's fill names fill pattern `{name}`, which the project doesn't have, so it is filled solid"),
                    );
                    &solid
                })
            });
            vec![(p, ink)]
        }
    };
    let masking = t.is_some_and(|t| t.masking);
    let angle = (x.1 - origin.1).atan2(x.0 - origin.0).to_degrees();
    let part = if masking { Part::Pattern } else { Part::Projection };
    paint_regions(d, m, &shape.regions, &RegionFill { layers, masking, placed: (origin, angle), part, foreground: false });
    if style.is_some() {
        for l in shape.lines.iter().filter(|l| !l.invisible) {
            d.line(&l.points(), BY_CATEGORY, ink, false);
        }
    }
}

/// Whether a plan at `detail` cutting at height `cut` draws `p`, as its form's Visibility Settings say (F8): where it has
/// none, always.
fn plan_draws(p: &crate::family::Piece, detail: Detail, cut: f64) -> bool {
    p.vis.is_none_or(|v| v.in_plan(detail, p.bottom < cut && cut < p.top))
}

/// A component seen from above: each of its forms' outlines, but where a higher form covers it (a
/// table's top over its legs), each in the subcategory its form is drawn in. Each stroke drawn is handed to `edge` with its piece's index in
/// `pieces`, even if a cut split the piece into several projected outlines.
fn component(d: &mut Drawing, m: &Model, pieces: &[crate::family::Piece], no_fill: bool, edge: impl FnMut(usize, P2, P2)) {
    // CSG may cut a hole, open an edge or separate the body into islands. Trace all projected
    // upward triangles so sloping faces and material below a blind recess also contribute.
    if d.owner.and_then(|id| m.elements.get(id)).is_some_and(|e| matches!(e, Element::Component(c) if !c.void_cuts.is_empty())) {
        let subs: Vec<Option<&'static str>> = pieces.iter().map(|p| p.sub).collect();
        let projected = pieces
            .iter()
            .enumerate()
            .flat_map(|(piece, p)| {
                let facets = p
                    .tris
                    .iter()
                    .map(|t| t.map(|q| P2(q[0], q[1])).to_vec())
                    .filter(|r| geom::area(r) > 1e-9)
                    .map(|r| (0, r))
                    .collect::<Vec<_>>();
                projected_rings(&facets).into_iter().map(|(r, holes)| (piece, r, holes, p.top)).collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        component_rings(d, m, projected.iter().map(|(i, r, h, z)| (*i, r.as_slice(), h.as_slice(), *z)), &subs, no_fill, edge);
    } else {
        outlined(d, m, pieces, no_fill, edge);
    }
}

/// [`component`] by its pieces' outlines, whatever cut them.
fn outlined(d: &mut Drawing, m: &Model, pieces: &[crate::family::Piece], no_fill: bool, edge: impl FnMut(usize, P2, P2)) {
    let subs: Vec<Option<&'static str>> = pieces.iter().map(|p| p.sub).collect();
    let rings = pieces.iter().enumerate().map(|(i, p)| (i, p.outline.as_slice(), p.holes.as_slice(), p.top));
    component_rings(d, m, rings, &subs, no_fill, edge);
}

/// The shortest stretch of a component's edge a plan draws where forms over it hide the rest, mm: what a form with a hole covers
/// is split into pieces that meet to within rounding, and an edge under it would show through as a dot at each joint.
const HAIR: f64 = 0.01;

fn component_rings<'a>(
    d: &mut Drawing,
    m: &Model,
    outlines: impl Clone + Iterator<Item = (usize, &'a [P2], &'a [Vec<P2>], f64)>,
    subs: &[Option<&'static str>],
    no_fill: bool,
    mut edge: impl FnMut(usize, P2, P2),
) {
    // An opening in an upper form exposes both the outlines and the pattern of what lies below.
    // Split only the perforated silhouettes and share them between both visibility tests.
    let perforated: Vec<_> =
        outlines.clone().filter(|(_, _, holes, _)| !holes.is_empty()).map(|(i, r, h, z)| (i, less_holes(vec![r.to_vec()], h), z)).collect();
    let covers = outlines
        .clone()
        .filter(|(_, _, holes, _)| holes.is_empty())
        .map(|(i, r, _, z)| (i, r, z))
        .chain(perforated.iter().flat_map(|(i, rings, z)| rings.iter().map(move |r| (*i, r.as_slice(), *z))));
    if !no_fill && pattern_style(d, false).is_some() {
        for (_, ring, holes, top) in outlines.clone() {
            let own = less_holes(vec![ring.to_vec()], holes);
            let visible = covers.clone().filter(|&(_, _, z)| z > top + 1e-6).fold(own, |rings, (_, r, _)| walls::minus(&rings, r));
            override_patterns(d, m, &visible, false, (P2(0.0, 0.0), 0.0));
        }
    }
    for (i, ring, holes, top) in outlines.clone() {
        d.sub(subs.get(i).copied().flatten());
        // Its outline and the holes in it (a sweep round a closed path).
        for (a, b) in std::iter::once(ring).chain(holes.iter().map(Vec::as_slice)).flat_map(geom::ring_edges) {
            let len = a.dist(b);
            if len < 1e-9 {
                continue;
            }
            let u = (b - a) * (1.0 / len);
            let mut hidden: Vec<(f64, f64)> = covers
                .clone()
                .filter(|&(j, _, z)| j != i && z > top + 1e-6)
                .flat_map(|(_, r, _)| view3d::crossings(r, a, u))
                .map(|(s0, s1)| (s0.max(0.0), s1.min(len)))
                .filter(|(s0, s1)| s1 > s0)
                .collect();
            hidden.sort_by(|x, y| x.0.total_cmp(&y.0));
            let mut at = 0.0;
            for (s0, s1) in hidden {
                if s0 > at + HAIR {
                    let (from, to) = (a + u * at, a + u * s0);
                    d.line(&[from, to], BY_CATEGORY, INK, false);
                    edge(i, from, to);
                }
                at = f64::max(at, s1);
            }
            if at == 0.0 || at < len - HAIR {
                let from = a + u * at;
                d.line(&[from, b], BY_CATEGORY, INK, false);
                edge(i, from, b);
            }
        }
    }
    d.sub(None);
}

#[derive(Clone, Copy)]
enum PaintedSurface<'a> {
    Named(&'a crate::fills::FillPattern),
    Hatch(Pattern),
}

type PaintedFaces<'a> = Vec<(PaintedSurface<'a>, Vec<Vec<P2>>)>;
type PaintedFaceKey<'a> = (Guid, &'a [Guid], &'a crate::family::FormFace, &'a str);
type PaintedTopsKey<'a> = (crate::component_geometry::Key, crate::family::Fineness, u64, Option<&'a str>, Vec<PaintedFaceKey<'a>>);

/// Visible patterned surfaces for copies of an upright shape in this plan pass. Their rings are in family coordinates.
/// The view range and materials are fixed for the pass. The base and occurrence paint can differ among copies.
#[derive(Default)]
struct PaintedTops<'a> {
    shared: BTreeMap<PaintedTopsKey<'a>, PaintedFaces<'a>>,
    points: usize,
}

impl<'a> PaintedTops<'a> {
    const MAX_SHAPES: usize = 128;
    const MAX_POINTS: usize = 64_000;

    /// Draw at Fine detail, from this component's own lattice when it is upright. A foreground override replaces paint.
    fn draw(
        &mut self,
        d: &mut Drawing,
        m: &'a Model,
        local: Option<(crate::family::Fineness, &[crate::family::Piece])>,
        c: &'a crate::model::Component,
        pieces: &[crate::family::Piece],
        range: (f64, f64),
    ) {
        if pattern_style(d, false).is_some_and(|s| s.foreground.is_some()) {
            return;
        }
        let all = c.params.get(crate::paint::KEY).and_then(|p| p.get("all")).and_then(serde_json::Value::as_str);
        let placed = m.component_placement(c);
        let anchor = if placed.upright {
            (P2(placed.origin[0], placed.origin[1]), placed.axes[0][1].atan2(placed.axes[0][0]).to_degrees())
        } else {
            (P2(0.0, 0.0), 0.0)
        };
        // Missing forms alter coverage. A tilted shape's local normals, projections and heights also differ from the plan's.
        if let Some((fineness, local)) = local
            && placed.upright
            && placed.axes[2] == [0.0, 0.0, 1.0]
            && placed.axes[..2].iter().all(|axis| axis[2] == 0.0)
        {
            let overrides = c.face_paint.iter().map(|p| (p.form, p.nested.as_slice(), &p.face, p.material.as_str())).collect();
            let key = (m.shape_key(c), fineness, placed.origin[2].to_bits(), all, overrides);
            if let Some(faces) = self.shared.get(&key) {
                Self::ink(d, faces, anchor, Some(&placed));
                return;
            }
            if self.shared.len() < Self::MAX_SHAPES && self.points < Self::MAX_POINTS {
                let faces = Self::faces(m, c, local, range, all, placed.origin[2]);
                Self::ink(d, &faces, anchor, Some(&placed));
                let points = faces.iter().flat_map(|(_, rings)| rings).map(Vec::len).sum::<usize>();
                if points <= Self::MAX_POINTS - self.points {
                    self.shared.insert(key, faces);
                    self.points += points;
                }
                return;
            }
        }
        let faces = Self::faces(m, c, pieces, range, all, 0.0);
        Self::ink(d, &faces, anchor, None);
    }

    /// Resolve material and view range before doing the visibility work. Faces without a pattern still occlude lower faces.
    fn faces(
        m: &'a Model,
        c: &crate::model::Component,
        pieces: &[crate::family::Piece],
        (cut, depth): (f64, f64),
        all: Option<&str>,
        base: f64,
    ) -> PaintedFaces<'a> {
        crate::component_geometry::up_faces(pieces, base, |u| {
            let z = base + u.z;
            if z > cut + TOL || z < depth - TOL {
                return None;
            }
            let p = &pieces[u.piece];
            let own = c.face_paint.iter().find(|q| q.form == p.form && q.nested == p.path && q.face == u.face).map(|q| q.material.as_str());
            let name = own.or(all).or_else(|| (!u.paint.is_empty()).then_some(u.paint.as_str()))?;
            let x = m.materials.get(name)?;
            if let Some(pattern) = x.surface_pattern.as_ref().and_then(|name| m.fill_patterns.get(name)) {
                Some((PaintedSurface::Named(pattern), pattern.is_solid()))
            } else {
                (x.surface != Pattern::None).then_some((PaintedSurface::Hatch(x.surface), true))
            }
        })
    }

    fn ink(d: &mut Drawing, faces: &PaintedFaces<'_>, anchor: (P2, f64), placement: Option<&crate::hosting::Placement>) {
        for (pattern, rings) in faces {
            let placed;
            let rings = if let Some(placement) = placement {
                placed = rings
                    .iter()
                    .map(|r| {
                        r.iter()
                            .map(|&P2(x, y)| {
                                let [x, y, _] = placement.place([x, y, 0.0]);
                                P2(x, y)
                            })
                            .collect()
                    })
                    .collect::<Vec<Vec<P2>>>();
                &placed
            } else {
                rings
            };
            match pattern {
                PaintedSurface::Named(pat) => fill_pattern(d, pat, rings, rings, FAINT, anchor),
                PaintedSurface::Hatch(Pattern::Solid) => {
                    let window = d.view.shown();
                    let pieces: Vec<_> = rings.iter().map(|ring| hatch_in_view(ring, window)).filter(|ring| ring.len() >= 3).collect();
                    let part = std::mem::replace(&mut d.part, Part::Pattern);
                    d.fill(&pieces, FAINT);
                    d.part = part;
                }
                PaintedSurface::Hatch(pattern) => {
                    for ring in rings {
                        surface(d, ring, *pattern, FAINT, anchor);
                    }
                }
            }
        }
    }
}

/// The shared nested instances of component `host` among `pieces`, the ones a plan draws of it, each made pickable by the
/// outlines of its own (T6b).
/// `marks`, whether the plan draws the host's symbols (it is of the host's level), and so the instances' of symbols alone.
fn nested_picks(d: &mut Drawing, m: &Model, (host, c): (Id, &crate::model::Component), pieces: &[crate::family::Piece], marks: bool) {
    if !m.families.get(&c.family).is_some_and(|f| f.nested.iter().any(|n| n.family.shared)) {
        return;
    }
    for (id, path) in m.nested_in(m.guid(host)) {
        let rings: Vec<Vec<(f32, f32)>> =
            pieces.iter().filter(|p| p.nested == path).map(|p| p.outline.iter().map(|q| d.view.px(*q)).collect()).collect();
        let lines: Vec<Vec<(f32, f32)>> = match m.elements.get(id) {
            Some(Element::Nested(n)) if marks && d.detail != Detail::Coarse => {
                n.marks.iter().filter_map(|k| k.polyline().map(|pts| pts.iter().map(|q| d.view.px(*q)).collect())).collect()
            }
            _ => Vec::new(),
        };
        if !rings.is_empty() || !lines.is_empty() {
            d.nested.push(NestedPick { id, host, depth: path.len(), rings, lines });
        }
    }
}

/// Where model point `p` is drawn in section or elevation `id` seen through `view`: along its line from its start, and up. None
/// for what isn't a section or an elevation.
pub fn section_px(m: &Model, id: Id, view: View, p: [f64; 3]) -> Option<(f32, f32)> {
    let v = m.section(id)?;
    let u = (v.end - v.start).unit();
    Some(view.px(P2((P2(p[0], p[1]) - v.start).dot(u), p[2])))
}

/// The host's shared nested instances projected into a section's drawing coordinates at its drawing tolerance.
pub fn section_nested(m: &Model, id: Id, view: View, host: Id) -> Vec<NestedPick> {
    m.nested_seen_with(host, &|p| section_px(m, id, view, p), |c| {
        crate::component_geometry::Components::for_section(m, section_fine_of(m, id, view)).pieces(c)
    })
}

/// Of `seen`, the shared nested instances within `tol` px of `at`, the shallower first, then the nearest: what Tab reaches
/// after their host.
pub fn nested_at(seen: &[NestedPick], at: (f32, f32), tol: f32) -> Vec<Id> {
    let p = P2(f64::from(at.0), f64::from(at.1));
    let mut hits: Vec<(usize, f64, Id)> =
        seen.iter().map(|n| (n.depth, n.distance(p), n.id)).filter(|(_, d, _)| *d <= f64::from(tol)).collect();
    hits.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    hits.into_iter().map(|(_, _, id)| id).collect()
}

/// The outlines of the holes shafts cut in a floor's or a ceiling's slabs.
/// The holes in plan that the voids of the components on face `seen` of floor, ceiling or roof `id` cut it with
/// ([`Model::hosted_voids`]): each void's slice a millimetre inside that face, under its middle, which is what a plan looking
/// at that face sees of it. None where nothing on its faces has voids that reach that far.
fn slab_holes(m: &Model, id: Id, seen: crate::hosting::FaceRole, omitted: Option<&std::collections::BTreeSet<Id>>) -> Vec<Vec<P2>> {
    let Some(g) = m.elements.guid(id) else { return Vec::new() };
    let inward = if seen == crate::hosting::FaceRole::Top { -1.0 } else { 1.0 };
    view3d::host_holes(m, id, omitted, |q| m.face_at(g, seen, [q.0, q.1]).filter(|a| a.on).map(|a| a.point[2] + inward))
}

/// `pieces` less each of `holes`: convex pieces where there are any, else as they are.
fn less_holes(pieces: Vec<Vec<P2>>, holes: &[Vec<P2>]) -> Vec<Vec<P2>> {
    walls::minus_each(pieces, holes)
}

fn holes(
    d: &mut Drawing,
    m: &Model,
    look: &Look,
    slabs: &[(Vec<[f64; 3]>, f64)],
    shafts_not_cutting: Option<&std::collections::BTreeSet<Id>>,
    omitted: Option<&std::collections::BTreeSet<Id>>,
    excluded: &[crate::ids::Guid],
) {
    let cut: std::collections::BTreeSet<Id> = slabs
        .iter()
        .flat_map(|(face, rise)| m.less_shafts_excluding(face, *rise, shafts_not_cutting, excluded).1)
        .filter(|id| !omitted.is_some_and(|ids| ids.contains(id)))
        .collect();
    // The hole's edge is the surrounding floor's or ceiling's: it owns and draws it, so a
    // plan drawn again splices it in (pass, drawer) order with its host's pass, hiding the
    // shaft category leaves no shaft-owned primitive, and picking the edge picks the host.
    // The shaft's own override (a demolished shaft's, its category's) is applied here, as a
    // demolished floor layer's is, since Look::dress paints by owner.
    for id in cut {
        if let Some(Element::Shaft(sh)) = m.elements.get(id) {
            let (weight, dash) = look.projection_line(id);
            let pen = weight.unwrap_or_else(|| style_of(m, Some(id), None).projection);
            let color = look.edge(id, FAINT);
            for ring in std::iter::once(&sh.boundary).chain(&sh.openings) {
                let pts = ring.iter().map(|q| d.view.px(*q)).collect();
                d.stroke(pts, pen, color, dash.and_then(|x| x.pattern(d.paper())), true);
            }
        }
    }
}

/// A slope arrow from `tail` up to `head`, and its slope beside its middle.
fn slope_arrow(d: &mut Drawing, tail: P2, head: P2, slope: f64) {
    d.line(&[tail, head], Pen::PROJECTION, INK, false);
    let (a, b) = (d.view.px(tail), d.view.px(head));
    let (x, y) = arrow(d, a, b);
    let text = format!("{}°", figure(slope));
    // Beside it, to its left on screen.
    let clear = font::width(&text, d.px(10.0)) / 2.0 * y.abs() + d.px(6.0) * x.abs() + d.px(4.0);
    d.text(&text, ((a.0 + b.0) / 2.0 + y * clear, (a.1 + b.1) / 2.0 - x * clear), d.px(10.0), INK);
}

/// A shaft cut in plan: its outline, and the diagonals of its box across it.
fn shaft(d: &mut Drawing, ring: &[P2], openings: &[Vec<P2>]) {
    d.line(ring, BY_CATEGORY, INK, true);
    for hole in openings {
        d.line(hole, BY_CATEGORY, INK, true);
    }
    let Some((lo, hi)) = bounds(ring) else { return };
    for (from, to) in [(lo, hi), (P2(lo.0, hi.1), P2(hi.0, lo.1))] {
        let u = (to - from).unit();
        // Off the box's corners by a hair: a diagonal through them touches two edges at a point the crossings' pairing
        // loses, leaving one of the two diagonals out.
        let nudge = u.perp() * 0.01;
        let from = from + nudge;
        for (s0, s1) in view3d::crossings(ring, from - u, u) {
            d.line(&[from - u + u * s0, from - u + u * s1], Pen::PROJECTION, INK, false);
        }
    }
}

/// How far apart a cut pattern's lines are, px of a sheet's drawing: a drafting pattern, 1.2 mm on the paper whatever the
/// scale, and zoomed as the paper is.
const GAP: f64 = 6.0;
/// How far apart a surface pattern's lines are, mm: a model pattern, its tiles and courses their
/// size in the building (a tile 200 mm square, a brick 250 by 100).
pub(crate) const MODULE: f64 = 100.0;
/// How wide a layer is to be, px of a sheet's drawing, to show its pattern: 0.8 mm on the paper (an 80 mm layer at 1 : 100),
/// whatever the zoom; narrower, it's filled instead.
const PATTERN_ROOM: f64 = 4.0;

/// Whether the boxes round two sets of points overlap: the quick test before the exact one.
fn boxes_meet(a: &[P2], b: &[P2]) -> bool {
    let bounds = |pts: &[P2]| {
        pts.iter().fold((P2(f64::INFINITY, f64::INFINITY), P2(f64::NEG_INFINITY, f64::NEG_INFINITY)), |(lo, hi), q| {
            (P2(lo.0.min(q.0), lo.1.min(q.1)), P2(hi.0.max(q.0), hi.1.max(q.1)))
        })
    };
    let ((alo, ahi), (blo, bhi)) = (bounds(a), bounds(b));
    alo.0 <= bhi.0 && blo.0 <= ahi.0 && alo.1 <= bhi.1 && blo.1 <= ahi.1
}

/// Framing `f`'s members in plan, in its structure layer `layer` (whose band the caller has cleared): each the cut plane at
/// `cut` passes through filled, in its material's cut pattern where it holds one, and outlined.
fn members_cut(d: &mut Drawing, m: &Model, f: &crate::framing::Framing, layer: &Layer, cut: f64, columns: &[&[P2]]) {
    let layer = Layer { material: f.material.clone(), ..layer.clone() };
    d.sub(Some("framing"));
    // Each ply cut on its own, outlined: a doubled stud shows as two.
    for member in f.members.iter().flat_map(crate::framing::edit::plies) {
        let Some([s0, s1]) = member.cut_at(cut) else { continue };
        let [a0, a1] = member.across;
        let ring = vec![f.at(s0, a0), f.at(s1, a0), f.at(s1, a1), f.at(s0, a1)];
        let room = (s1 - s0).min(a1 - a0) * d.view.scale;
        for piece in outside_columns(vec![ring], columns) {
            if pattern_style(d, true).is_some() {
                d.fill(std::slice::from_ref(&piece), PAPER);
                override_patterns(d, m, std::slice::from_ref(&piece), true, (P2(0.0, 0.0), 0.0));
            } else {
                d.fill(std::slice::from_ref(&piece), POCHE);
            }
            cut_layer(d, m, &layer, &piece, f.x_axis, room);
            d.line(&piece, Pen::PROJECTION, INK, true);
        }
    }
    d.sub(None);
}

/// `rings` less the outlines of the columns the plan cuts (convex, a rectangle or a round one's polygon): what of a wall's layer
/// is not inside one.
fn outside_columns(rings: Vec<Vec<P2>>, columns: &[&[P2]]) -> Vec<Vec<P2>> {
    columns.iter().fold(rings, |rings, hole| {
        rings.into_iter().flat_map(|r| if boxes_meet(&r, hole) { geom::subtract_convex(&r, hole) } else { vec![r] }).collect()
    })
}

/// The parts of `line` outside the columns' outlines.
fn lines_outside_columns(line: &[P2], columns: &[&[P2]]) -> Vec<Vec<P2>> {
    columns.iter().fold(vec![line.to_vec()], |lines, hole| {
        lines.into_iter().flat_map(|l| if boxes_meet(&l, hole) { geom::line_outside_convex(&l, hole) } else { vec![l] }).collect()
    })
}

/// A slanted compound wall's layers where a section's line (from `start`, running `u`) cuts it, `cut` its pieces there in the
/// section's `[along, up]`: each layer the part of them between where the line crosses the layer's two boundaries, which lean
/// across the section with it; a thin line up each boundary between two, within the cut. A straight wall's boundaries are
/// planes, crossed as whole lines from its foot to its top, so a cut of its leaning top alone is layered too; a curved one's are
/// cones, crossed along its length in bands of height, each joined straight. Where the line runs along a straight one's, or
/// crosses a curved one's a different number of times at a band's bottom and top, that part stays in poché.
fn leaning_layers(
    d: &mut Drawing,
    m: &Model,
    (wall, w): (Id, &crate::model::Wall),
    layers: &[Layer],
    (start, u): (P2, P2),
    cut: &[Vec<P2>],
    look: &Look,
) {
    let phase = look.phase();
    let statuses = m.wall_layer_statuses_at(w, phase);
    let (foot, head) = (m.base_z(w), m.top_z(w));
    if !(head - foot).is_finite() || head - foot <= 1e-6 {
        return;
    }
    let axis = walls::Axis::of(w);
    let wide = 1.0 / w.slant.clamp(-walls::MAX_SLANT, walls::MAX_SLANT).to_radians().cos();
    // How far along the line it crosses each boundary at height `z`.
    let crossings = |z: f64| -> Vec<Vec<f64>> {
        if axis.arc().is_none() {
            let (a, b) = (axis.start, axis.end);
            return walls::boundaries_at(m, w, phase)
                .into_iter()
                .map(|off| {
                    let off = off * wide + walls::lean(m, w, z);
                    let (p, q) = (axis.at(0.0, off), axis.at(0.0, off) + (b - a).unit());
                    geom::line_intersection(start, start + u, p, q).map(|x| (x - start).dot(u)).into_iter().collect()
                })
                .collect();
        }
        walls::layer_geometry_at_in_phase(m, wall, None, Some(z), phase)
            .lines
            .iter()
            .map(|line| {
                let mut xs: Vec<f64> = line
                    .windows(2)
                    .filter_map(|seg| {
                        let &[p, q] = seg else { return None };
                        let x = geom::line_intersection(start, start + u, p, q).filter(|x| geom::dist_to_segment(*x, p, q) < 1e-6)?;
                        Some((x - start).dot(u))
                    })
                    .collect();
                xs.sort_by(f64::total_cmp);
                xs.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
                xs
            })
            .collect()
    };
    // A straight wall's in one band, its top and foot run on to take in all it is cut; a curved one's in twelve, each halved
    // (up to four times) where the line crosses its boundaries unlike at its bottom and top, as it does by the wall's end.
    let (bands, splits) = if axis.arc().is_none() { (1, 0) } else { (12, 4) };
    let height = |i: usize| if i >= bands { head } else { foot + (head - foot) * i as f64 / bands as f64 };
    let mut todo: Vec<(f64, f64, u32)> = (0..bands).rev().map(|i| (height(i), height(i + 1), 0)).collect();
    // What lies on the side of the line from `p0` to `p1` that `toward` does.
    let side = |(p0, p1): (P2, P2), toward: P2| {
        let s = (p1 - p0).cross(toward - p0).signum();
        move |q: P2| s * (p1 - p0).cross(q - p0)
    };
    let mid = |(p0, p1): (P2, P2)| (p0 + p1) * 0.5;
    while let Some((z0, z1, split)) = todo.pop() {
        let (low, high) = (crossings(z0), crossings(z1));
        let n = low.first().map_or(0, Vec::len);
        if n == 0 || low.iter().chain(&high).any(|xs| xs.len() != n) {
            if split < splits {
                let half = (z0 + z1) / 2.0;
                todo.extend([(half, z1, split + 1), (z0, half, split + 1)]);
            }
            continue;
        }
        // Each boundary, once for each time the line crosses it: from the band's bottom to its top.
        let bounds: Vec<Vec<(P2, P2)>> =
            low.iter().zip(&high).map(|(a, b)| a.iter().zip(b).map(|(x0, x1)| (P2(*x0, z0), P2(*x1, z1))).collect()).collect();
        // The band of the cut: all of it in one band, else from its bottom to its top (the lowest and highest running on).
        let within = |r: &Vec<P2>| -> Vec<P2> {
            let r = if z0 > foot { geom::clip(r, |q| q.1 - z0) } else { r.clone() };
            if z1 < head { geom::clip(&r, |q| z1 - q.1) } else { r }
        };
        let pieces: Vec<Vec<P2>> = cut.iter().map(within).filter(|r| r.len() >= 3).collect();
        for (k, layer) in layers.iter().enumerate() {
            let (Some(a), Some(b)) = (bounds.get(k), bounds.get(k + 1)) else { continue };
            for (&outer, &inner) in a.iter().zip(b) {
                let (within_outer, within_inner) = (side(outer, mid(inner)), side(inner, mid(outer)));
                // As thick as it is, in every band alike.
                let room = layer.thickness * d.view.scale;
                for r in &pieces {
                    let part = geom::clip(&geom::clip(r, within_outer), within_inner);
                    if part.len() >= 3 && geom::area(&part).abs() > 1e-6 {
                        cut_layer(d, m, layer, &part, P2(1.0, 0.0), room);
                        match statuses.get(k) {
                            Some(crate::model::LayerStatus::Demolished) => demolished_band(d, look, &part),
                            Some(crate::model::LayerStatus::New) => new_band(d, look, &part),
                            _ => {}
                        }
                    }
                }
            }
        }
        for line in bounds.iter().skip(1).take(bounds.len().saturating_sub(2)) {
            for &(p0, p1) in line {
                let way = (p1 - p0).unit();
                for r in &pieces {
                    for (t0, t1) in view3d::crossings(r, p0, way) {
                        d.part(Part::Pattern);
                        d.line(&[p0 + way * t0, p0 + way * t1], Pen::PROJECTION, INK, false);
                        d.part(Part::Cut);
                    }
                }
            }
        }
    }
}

/// A layer demolished in the view's phase, washed in the demolished override over its
/// band and outlined in it, as a demolished element's cut is drawn. Only an override
/// that says something draws it; by category it would look as the layer already does.
fn demolished_band(d: &mut Drawing, look: &Look, ring: &[P2]) {
    status_band(d, look.demolished(), ring);
}

/// A wall layer new in the view's phase, washed in the new-work override over its band
/// and outlined in it, as a new element's cut is drawn.
fn new_band(d: &mut Drawing, look: &Look, ring: &[P2]) {
    status_band(d, look.new_work(), ring);
}

/// `ring` washed in `over`'s cut style and outlined in it, where the override says
/// something; by category it would look as the layer already does.
pub(super) fn status_band(d: &mut Drawing, over: Option<&crate::graphics::Override>, ring: &[P2]) {
    status_band_lines(d, over, ring, std::slice::from_ref(&ring.to_vec()));
}

/// `ring` washed whole in `over`'s cut style and outlined by `lines` in it:
/// a region's band fills its cell entire, while its outline stands only
/// where a frontier stands — not along the face of a demolished wall
/// between two regions of one room and one composition.
fn status_band_lines(d: &mut Drawing, over: Option<&crate::graphics::Override>, ring: &[P2], lines: &[Vec<P2>]) {
    let Some(style) = over.map(|o| &o.cut).filter(|s| !s.is_empty()) else { return };
    let color = style.color.map_or(INK, |[r, g, b]| Rgb(r, g, b));
    let pen = style.weight.unwrap_or(Pen::CUT);
    let wash = Rgb(
        ((u16::from(color.0) + 3 * u16::from(PAPER.0)) / 4) as u8,
        ((u16::from(color.1) + 3 * u16::from(PAPER.1)) / 4) as u8,
        ((u16::from(color.2) + 3 * u16::from(PAPER.2)) / 4) as u8,
    );
    d.fill(&[ring.to_vec()], wash);
    for line in lines {
        if style.dash.is_some() {
            d.dashed(line, pen, color, line.len() > 2);
        } else {
            d.line(line, pen, color, line.len() > 2);
        }
    }
}

/// The internal edges of slab `id`'s regions in this phase — where two
/// regions of one room and one effective composition meet, in this piece
/// or across the pieces of the set the marking reads
/// ([`crate::room_outline::slab_room_context`]) — so no perimeter, band
/// outline or original boundary stands there. `divisions` caches each
/// piece's division for the drawing pass. No region of a room read, no
/// internal edge: the element whole, as it always was.
fn slab_internal_edges(
    m: &Model,
    id: Id,
    phase: Option<&str>,
    regions: Option<&[crate::model::OutlineRegion]>,
    divisions: &mut BTreeMap<Id, Vec<crate::model::OutlineRegion>>,
) -> Vec<(P2, P2)> {
    let Some(regions) = regions.filter(|regions| regions.iter().any(|region| region.room.is_some())) else { return Vec::new() };
    let Some(phase_name) = m.floor_phase(phase) else { return Vec::new() };
    let sets = crate::room_outline::slab_room_context(m, id, phase_name, regions, divisions);
    let context: Vec<(&Element, &crate::model::OutlineRegion)> = sets
        .iter()
        .filter_map(|(piece, regions)| m.elements.get(*piece).map(|e| regions.iter().map(move |region| (e, region))))
        .flatten()
        .collect();
    crate::room_outline::internal_region_edges(m, phase, &context)
}

/// What a section cuts of stair `st` along unit `u` from `p`, `len` long, drawn `first` along it, told apart: its structure,
/// its finishes, its nosings and its coves, each group of a material its material's cut pattern, with a thin line round it. A
/// stair all of one material and one group stays as it is cut.
fn stair_pieces(d: &mut Drawing, m: &Model, st: &Stair, look: &Look, (p, u, len): (P2, P2, f64), first: f64) {
    let (Some(owner), Some(t)) = (d.owner, m.types.stair.get(&st.type_name)) else { return };
    type Group = ((String, stairs::Role), Vec<Vec<P2>>);
    let mut groups: Vec<Group> = Vec::new();
    for solid in stairs::solids(m, st).unwrap_or_default() {
        // An edge shaped on its own tread is that board's: only one of a profile or a material is a piece on it.
        let own = t.nosing_profile.is_some() || !t.nosing_material.is_empty();
        let role = if solid.role == stairs::Role::Nosing && !own { stairs::Role::Body } else { solid.role };
        let key = (solid.material(t).to_string(), role);
        let solid = view3d::Solid::of_stair(owner, &solid);
        if !solid.seen_in(look) {
            continue;
        }
        let rings: Vec<Vec<P2>> =
            solid.section_cuts(p, u, len).into_iter().map(|r| r.into_iter().map(|q| P2(q.0 + first, q.1)).collect()).collect();
        match groups.iter_mut().find(|(k, _)| *k == key) {
            _ if rings.is_empty() => {}
            Some((_, all)) => all.extend(rings),
            None => groups.push((key, rings)),
        }
    }
    if groups.len() < 2 {
        return;
    }
    for ((material, role), rings) in &groups {
        let structure = *role == stairs::Role::Body && *material == t.material;
        let function = if structure { Function::Structure } else { Function::Finish };
        let layer = Layer { function, material: material.clone(), ..Default::default() };
        for ring in rings {
            let (lo, hi) = ring.iter().fold((P2(f64::MAX, f64::MAX), P2(f64::MIN, f64::MIN)), |(lo, hi), q| {
                (P2(lo.0.min(q.0), lo.1.min(q.1)), P2(hi.0.max(q.0), hi.1.max(q.1)))
            });
            let room = (hi.0 - lo.0).min(hi.1 - lo.1) * d.view.scale;
            cut_layer(d, m, &layer, ring, P2(1.0, 0.0), room);
        }
    }
    d.part(Part::Pattern);
    for (_, rings) in groups.into_iter().filter(|((material, role), _)| *role != stairs::Role::Body || *material != t.material) {
        let pieces: Vec<(Id, Vec<P2>)> = rings.into_iter().map(|r| (owner, r)).collect();
        for run in union_edges(&pieces, 1.0, None, &|_| true).into_iter().flat_map(|(_, runs)| runs) {
            d.line(&run, Pen::PROJECTION, INK, false);
        }
    }
    d.part(Part::Cut);
}

/// A layer where it's cut, along `ring`: where it's `room` px wide or more, its material's cut
/// pattern over the paper, its courses along unit `u`; else, unless it's its element's structure
/// (which stays poché), lighter.
fn cut_layer(d: &mut Drawing, m: &Model, layer: &Layer, ring: &[P2], u: P2, room: f64) {
    let over = pattern_style(d, true);
    // The paper's pixels: the layer as wide on it, and the pattern's lines as far apart, however near the view is.
    let paper = f64::from(d.paper);
    let room = if paper > 0.0 { room / paper } else { 0.0 };
    let gap = GAP * paper;
    if over.as_ref().is_some_and(|s| s.foreground.is_some()) {
        return;
    }
    let material = m.materials.get(&layer.material);
    let pattern = material.map_or(Pattern::None, |x| x.cut);
    let fill = material.and_then(|x| x.cut_pattern.as_ref()).and_then(|n| m.fill_patterns.get(n));
    let back = material
        .and_then(|x| x.cut_background.as_ref())
        .filter(|b| b.shows() && (gap >= 2.0 || b.fill.is_some() || b.pattern == Pattern::Solid));
    let ink = material.and_then(|x| x.cut_color).map_or(INK, |[r, g, b]| Rgb(r, g, b));
    let along = (P2(0.0, 0.0), u.1.atan2(u.0).to_degrees());
    let lines = pattern != Pattern::None && gap >= 2.0;
    // A picture in place of its patterns.
    let picture = material.and_then(|x| x.cut_image.as_ref()).and_then(|t| Sampler::new(t, [128; 3], &m.images));
    if let Some(s) = picture.filter(|_| room >= PATTERN_ROOM && d.detail == Detail::Fine) {
        image_fill(d, &s, ring, along);
        return;
    }
    if room >= PATTERN_ROOM && d.detail == Detail::Fine && (fill.is_some() || lines || back.is_some()) {
        if over.is_none() {
            d.fill(&[ring.to_vec()], PAPER);
        }
        if let Some(b) = back {
            let tint = b.color.map_or(INK, |[r, g, b]| Rgb(r, g, b));
            match b.fill.as_ref().and_then(|n| m.fill_patterns.get(n)) {
                Some(p) => fill_pattern(d, p, &[ring.to_vec()], &[ring.to_vec()], tint, along),
                None => hatch(d, ring, b.pattern, u, tint, gap / d.view.scale, P2(0.0, 0.0)),
            }
        }
        // A fill pattern of the project's, its courses along the layer; else one drawn in code.
        if let Some(p) = fill {
            fill_pattern(d, p, &[ring.to_vec()], &[ring.to_vec()], ink, along);
        } else if lines {
            hatch(d, ring, pattern, u, ink, gap / d.view.scale, P2(0.0, 0.0));
        }
    } else if layer.function != Function::Structure && over.is_none() {
        d.fill(&[ring.to_vec()], LIGHT_POCHE);
    }
}

/// A legend's sample of type `name` of `category`, in the box `ring` (px): a filled region's patterns in their colours; a
/// layered type's layers as a section cuts them, a wall's from its exterior at the left, the rest's from the top down, each
/// as wide as its share of the thickness. False, and nothing drawn, for a type with neither.
pub(crate) fn type_sample(d: &mut Drawing, m: &Model, category: &str, name: &str, ring: &[(f32, f32); 4]) -> bool {
    let corners = ring.map(|p| d.view.mm(p));
    let one = [corners.to_vec()];
    let category = crate::commands::category(category);
    if category == "region" {
        let Some(t) = m.region_types.get(name) else { return false };
        for (pattern, [r, g, b]) in [(&t.background, t.background_color), (&t.foreground, t.foreground_color)] {
            let Some(p) = pattern.as_ref().and_then(|n| m.fill_patterns.get(n)) else { continue };
            // A model pattern's courses are as large as the building's, far past a sample: drawn on paper as at 1 : 50.
            let small = (p.target == crate::fills::Target::Model)
                .then(|| crate::fills::FillPattern { drawn: Some(50.0), ..p.clone() }.retargeted(crate::fills::Target::Drafting));
            fill_pattern(d, small.as_ref().unwrap_or(p), &one, &one, Rgb(r, g, b), (corners[3], 0.0));
        }
        return true;
    }
    let layers = match category.as_str() {
        "wall" => m.types.wall.get(name).map(|t| &t.layers),
        "floor" | "hardscape" => m.types.floor.get(name).map(|t| &t.layers),
        "roof" => m.types.roof.get(name).map(|t| &t.layers),
        "ceiling" => m.types.ceiling.get(name).map(|t| &t.layers),
        "toposolid" => m.types.toposolid.get(name).map(|t| &t.layers),
        _ => None,
    };
    let Some(layers) = layers else { return false };
    let part = std::mem::replace(&mut d.part, Part::Pattern);
    d.fill(&one, POCHE);
    let total: f64 = layers.iter().map(|l| l.thickness).sum();
    if total.is_finite() && total > 0.0 {
        let detail = std::mem::replace(&mut d.detail, Detail::Fine);
        // Across the layers, and along them.
        let [nw, ne, se, sw] = corners;
        let (across, along) = if category == "wall" { (ne - nw, sw - nw) } else { (sw - nw, se - sw) };
        let mut from = 0.0;
        for (k, layer) in layers.iter().enumerate() {
            let to = from + layer.thickness / total;
            let (a, b) = (nw + across * from, nw + across * to);
            if layer.thickness > 0.0 {
                cut_layer(d, m, layer, &[a, b, b + along, a + along], along.unit(), a.dist(b) * d.view.scale);
            }
            if k > 0 {
                d.line(&[a, a + along], Pen::HAIRLINE, INK, false);
            }
            from = to;
        }
        d.detail = detail;
    }
    d.part = part;
    true
}

/// What a 3D view's section box shows where it cuts element `owner` (one of its layers, where `layer` is one), over `ring` (mm,
/// in the box face's plane), as a section at 1 : `n` and `detail` shows it: the view's cut pattern override where it gives one,
/// else the layer's material's cut pattern, its courses along unit `u`. The colour a solid pattern fills it with, if one does,
/// and the strokes of the rest in their colours, mm in the same plane.
pub(crate) fn cap_fill(
    m: &Model,
    look: &Look,
    (owner, layer): (Id, Option<&Layer>),
    ring: &[P2],
    u: P2,
    (n, detail): (f64, Detail),
) -> (Option<Rgb>, Vec<([P2; 2], Rgb)>) {
    let (lo, hi) = ring.iter().fold((P2(f64::MAX, f64::MAX), P2(f64::MIN, f64::MIN)), |(lo, hi), q| {
        (P2(lo.0.min(q.0), lo.1.min(q.1)), P2(hi.0.max(q.0), hi.1.max(q.1)))
    });
    let over = look.pattern_style(owner, true).cloned();
    if ring.len() < 3 || lo.0 > hi.0 || !(n.is_finite() && n > 0.0) || (over.is_none() && layer.is_none()) {
        return (None, Vec::new());
    }
    // A drawing as dense as a sheet's, of the paper the view stands for: its patterns spaced as they print.
    let scale = sheet::DENSITY / n;
    let side = |a: f64| ((a * scale).ceil() + 4.0).clamp(1.0, f64::from(u16::MAX)) as u32;
    let view =
        View { angle: 0.0, scale, cx: (lo.0 + hi.0) / 2.0, cy: (lo.1 + hi.1) / 2.0, width: side(hi.0 - lo.0), height: side(hi.1 - lo.1) };
    let mut d = Drawing::new(view);
    (d.paper, d.detail, d.owner) = (paper_of(n, scale), detail, Some(owner));
    if let Some(s) = over {
        d.pattern_styles.insert(owner, [Default::default(), s]);
        override_patterns(&mut d, m, &[ring.to_vec()], true, (P2(0.0, 0.0), 0.0));
    } else if let Some(layer) = layer {
        // How wide the layer is: a strip's area over half its length round.
        let round: f64 = geom::ring_edges(ring).map(|(a, b)| a.dist(b)).sum();
        let room = if round > 0.0 { 2.0 * geom::area(ring).abs() / round * scale } else { 0.0 };
        cut_layer(&mut d, m, layer, ring, u, room);
    }
    let (mut base, mut strokes) = (None, Vec::new());
    for (prim, part) in d.prims.iter().zip(&d.parts) {
        match prim {
            Prim::Fill { color, .. } if *part == Part::Pattern => base = Some(*color),
            // An image fill: its colour on average, a section box's cap being of one colour.
            Prim::Image { rgba, .. } if *part == Part::Pattern => base = average(rgba).or(base),
            Prim::Line { pts, color, .. } => {
                strokes.extend(pts.windows(2).filter_map(|w| Some(([view.mm(*w.first()?), view.mm(*w.get(1)?)], *color))))
            }
            _ => {}
        }
    }
    (base, strokes)
}

/// The average colour of the pixels of `rgba` that show.
fn average(rgba: &[u8]) -> Option<Rgb> {
    let (sum, n) = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[3] > 0)
        .fold(([0_u64; 3], 0_u64), |(s, n), p| ([s[0] + u64::from(p[0]), s[1] + u64::from(p[1]), s[2] + u64::from(p[2])], n + 1));
    (n > 0).then(|| Rgb((sum[0] / n) as u8, (sum[1] / n) as u8, (sum[2] / n) as u8))
}

/// What material `x` shows on a surface over `piece`: its background, then its foreground over it, each in its colour, else in
/// `ink`, placed as `placed` says.
fn material_surface(d: &mut Drawing, m: &Model, x: &Material, piece: &[P2], ink: Rgb, placed: impl Into<Placed>) {
    let placed = placed.into();
    let from = d.prims.len();
    if let Some(s) = x.surface_image.as_ref().and_then(|t| Sampler::new(t, x.color, &m.images)) {
        image_fill(d, &s, piece, placed);
        see_through(d, from);
        return;
    }
    let tint = |c: Option<[u8; 3]>| c.map_or(ink, |[r, g, b]| Rgb(r, g, b));
    let one = std::slice::from_ref;
    let piece = piece.to_vec();
    if let Some(b) = x.surface_background.as_ref().filter(|b| b.shows()) {
        match b.fill.as_ref().and_then(|n| m.fill_patterns.get(n)) {
            Some(p) => fill_pattern(d, p, one(&piece), one(&piece), tint(b.color), placed),
            None => surface(d, &piece, b.pattern, tint(b.color), placed),
        }
    }
    match x.surface_pattern.as_ref().and_then(|n| m.fill_patterns.get(n)) {
        Some(p) => fill_pattern(d, p, one(&piece), one(&piece), tint(x.surface_color), placed),
        None => surface(d, &piece, x.surface, tint(x.surface_color), placed),
    }
    see_through(d, from);
}

/// The solid fills and the pictures of the surface drawn since `from` made as transparent as the view makes its element, so
/// what the plan draws under it (a CAD drawing, a scan, the ground) shows through. A pattern's lines stay as they are.
fn see_through(d: &mut Drawing, from: usize) {
    let Some(percent) = d.owner.and_then(|id| d.transparencies.get(&id)).copied() else { return };
    for (prim, part) in d.prims.iter_mut().zip(d.parts.iter_mut()).skip(from) {
        match prim {
            Prim::Fill { .. } if *part == Part::Pattern => *part = Part::SeenThrough(percent),
            Prim::Image { rgba, .. } => {
                let alpha = u16::from(opacity(percent));
                for [.., a] in rgba.as_chunks_mut::<4>().0 {
                    *a = (u16::from(*a) * alpha / 255) as u8;
                }
            }
            _ => {}
        }
    }
}

/// The most pixels a drawing's image fills cover between them; past it, the rest are filled in their pictures' average colour.
pub const MAX_IMAGE_FILL: usize = 8_000_000;

/// A picture laid over `ring` (mm), as image fill `s` says, placed as `placed` says (an origin, and degrees turned): the pixels
/// of the drawing inside the ring, each the colour of the picture there, as one picture over the ring's box on the view.
fn image_fill(d: &mut Drawing, s: &Sampler, ring: &[P2], placed: impl Into<Placed>) {
    let placed = placed.into();
    if ring.len() < 3 {
        return;
    }
    let part = std::mem::replace(&mut d.part, Part::Pattern);
    let pts: Vec<(f64, f64)> = ring.iter().map(|q| d.view.px(*q)).map(|(x, y)| (f64::from(x), f64::from(y))).collect();
    let (lo, hi) = pts
        .iter()
        .fold(((f64::MAX, f64::MAX), (f64::MIN, f64::MIN)), |(lo, hi), q| ((lo.0.min(q.0), lo.1.min(q.1)), (hi.0.max(q.0), hi.1.max(q.1))));
    // What of its box the view shows, whole pixels.
    let (x0, y0) = (lo.0.floor().max(0.0), lo.1.floor().max(0.0));
    let (x1, y1) = (hi.0.ceil().min(f64::from(d.view.width)), hi.1.ceil().min(f64::from(d.view.height)));
    if !(x0 < x1 && y0 < y1) {
        d.part = part;
        return;
    }
    let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
    if d.pictured.saturating_add(w * h) > MAX_IMAGE_FILL {
        d.limited = true;
        d.fill(&[ring.to_vec()], s.average());
        let note = "a view holds more image fills than it draws at once, so some show their picture's average colour: zoom in".to_string();
        if d.notes.len() < 32 && !d.notes.contains(&note) {
            d.notes.push(note);
        }
        d.part = part;
        return;
    }
    d.pictured += w * h;
    let foot = 1.0 / (d.view.scale * placed.scale).max(f64::MIN_POSITIVE);
    let (sin, cos) = placed.angle.to_radians().sin_cos();
    let (sin, cos) = (sin / placed.scale, cos / placed.scale);
    let mut rgba = vec![0_u8; w * h * 4];
    let mut crossings = Vec::new();
    for (row, line) in rgba.chunks_exact_mut(w * 4).enumerate() {
        // Where the ring crosses the middle of this row of pixels, left to right: inside between each pair.
        let y = y0 + row as f64 + 0.5;
        crossings.clear();
        for (a, b) in pts.iter().zip(pts.iter().cycle().skip(1)) {
            if (a.1 <= y) != (b.1 <= y) {
                crossings.push(a.0 + (y - a.1) / (b.1 - a.1) * (b.0 - a.0));
            }
        }
        crossings.sort_by(f64::total_cmp);
        for [a, b] in crossings.as_chunks::<2>().0 {
            let (from, to) = ((a - x0 - 0.5).ceil().max(0.0) as usize, ((b - x0 - 0.5).floor() + 1.0).max(0.0) as usize);
            for col in from..to.min(w) {
                let q = d.view.mm(((x0 + col as f64 + 0.5) as f32, y as f32));
                let (dx, dy) = (q.0 - placed.at.0, q.1 - placed.at.1);
                let Rgb(r, g, b) = s.at(dx * cos + dy * sin, dy * cos - dx * sin, foot);
                if let Some(px) = line.get_mut(col * 4..col * 4 + 4) {
                    px.copy_from_slice(&[r, g, b, 255]);
                }
            }
        }
    }
    d.push(Prim::Image { at: (x0 as f32, y0 as f32), width: w as u32, height: h as u32, rgba, ink: false, angle: 0.0, full: None });
    d.part = part;
}

/// A pattern drawn small, to show in a list: whether it fills, and its lines, in a box `w` by `h`, y down.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Swatch {
    pub solid: bool,
    pub lines: Vec<[P2; 2]>,
}

/// `pattern` as a [`Swatch`] `w` by `h` across.
pub fn pattern_swatch(pattern: Pattern, w: f64, h: f64) -> Swatch {
    if pattern == Pattern::Solid {
        return Swatch { solid: true, lines: Vec::new() };
    }
    if !(w.is_finite() && h.is_finite() && w >= 1.0 && h >= 1.0 && w <= 4096.0 && h <= 4096.0) {
        return Swatch::default();
    }
    let view = View { angle: 0.0, scale: 1.0, cx: w / 2.0, cy: h / 2.0, width: w.ceil() as u32, height: h.ceil() as u32 };
    let mut d = Drawing::new(view);
    let ring = [P2(0.0, 0.0), P2(w, 0.0), P2(w, h), P2(0.0, h)];
    hatch(&mut d, &ring, pattern, P2(1.0, 0.0), INK, SWATCH_GAP, P2(0.0, 0.0));
    let mut lines = Vec::new();
    for prim in &d.prims {
        if let Prim::Line { pts, .. } = prim {
            let at = |q: &(f32, f32)| P2(f64::from(q.0), f64::from(q.1));
            lines.extend(pts.windows(2).filter_map(|s| in_box([at(s.first()?), at(s.get(1)?)], w, h)));
        }
    }
    Swatch { solid: false, lines }
}

/// What of a line lies in the box `w` by `h`: a pattern's dashes start inside and may run past its edge.
fn in_box([a, b]: [P2; 2], w: f64, h: f64) -> Option<[P2; 2]> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (mut from, mut to) = (0.0_f64, 1.0_f64);
    for (d, room) in [(-dx, a.0), (dx, w - a.0), (-dy, a.1), (dy, h - a.1)] {
        if d == 0.0 {
            if room < 0.0 {
                return None;
            }
        } else if d < 0.0 {
            from = from.max(room / d);
        } else {
            to = to.min(room / d);
        }
    }
    (from < to).then_some([P2(a.0 + dx * from, a.1 + dy * from), P2(a.0 + dx * to, a.1 + dy * to)])
}

/// A surface pattern over `ring`, where its lines are far enough apart to read: its courses turned by `placed`'s angle
/// and its lines started at its origin, as a named fill pattern's are — one paving over every piece of a shaped slab.
fn surface(d: &mut Drawing, ring: &[P2], pattern: Pattern, color: Rgb, placed: impl Into<Placed>) {
    let Placed { at: origin, angle, scale } = placed.into();
    let module = MODULE * scale;
    // A solid one has no lines to run together.
    if pattern == Pattern::Solid || module * d.view.scale >= GAP / 2.0 {
        let (sin, cos) = angle.to_radians().sin_cos();
        hatch(d, ring, pattern, P2(cos, sin), color, module, origin);
    }
}

/// `pattern` over `ring` (model mm), as far as the view shows it: its lines `gap` mm apart, thin,
/// its courses along unit `u`; an insulation's zigzag along the ring's length, side to side.
fn hatch(d: &mut Drawing, ring: &[P2], pattern: Pattern, u: P2, color: Rgb, gap: f64, origin: P2) {
    let part = std::mem::replace(&mut d.part, Part::Pattern);
    hatching(d, ring, pattern, u, color, gap, origin);
    d.part = part;
}

fn hatch_in_view(ring: &[P2], [lo, hi]: [P2; 2]) -> Vec<P2> {
    [(P2(1.0, 0.0), lo.0), (P2(-1.0, 0.0), -hi.0), (P2(0.0, 1.0), lo.1), (P2(0.0, -1.0), -hi.1)]
        .into_iter()
        .fold(ring.to_vec(), |r, (n, k)| geom::clip(&r, |q| q.dot(n) - k))
}

fn hatching(d: &mut Drawing, ring: &[P2], pattern: Pattern, u: P2, color: Rgb, gap: f64, origin: P2) {
    // The box the view shows, whole however it is turned.
    let ring = hatch_in_view(ring, d.view.shown());
    if ring.len() < 3 || pattern == Pattern::None {
        return;
    }
    if pattern == Pattern::Solid {
        d.fill(&[ring], color);
        return;
    }
    let span = |dir: P2| ring.iter().map(|q| q.dot(dir)).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| (a.min(x), b.max(x)));
    let n = u.perp();
    let mut segment = |d: &mut Drawing, from: P2, dir: P2, s0: f64, s1: f64| {
        for (a, b) in view3d::crossings(&ring, from, dir) {
            let (a, b) = (a.max(s0), b.min(s1));
            if b > a {
                d.line(&[from + dir * a, from + dir * b], Pen::FINE, color, false);
            }
        }
    };
    // Lines along `dir`, `step` apart across it, `shift` along it from line to line.
    let lines = |d: &mut Drawing, dir: P2, step: f64, seg: &mut dyn FnMut(&mut Drawing, P2, P2, f64, f64)| {
        let ((a0, _), (c0, c1)) = (span(dir), span(dir.perp()));
        if (c1 - c0) / step > 2000.0 {
            return;
        }
        // Its lines lie where the pattern puts them all over the model, not at this ring's own extent: one paving over
        // every piece of a shaped slab, and turned as the view's origin and angle say.
        let on = origin.dot(dir.perp());
        let mut k = ((c0 - on) / step).ceil();
        while on + k * step <= c1 {
            seg(d, dir.perp() * (on + k * step) + dir * (a0 - 1.0), dir, f64::NEG_INFINITY, f64::INFINITY);
            k += 1.0;
        }
    };
    let turned = |deg: f64| {
        let (sin, cos) = deg.to_radians().sin_cos();
        P2(u.0 * cos - u.1 * sin, u.0 * sin + u.1 * cos)
    };
    match pattern {
        Pattern::None | Pattern::Solid => {}
        Pattern::Diagonal => lines(d, turned(45.0), gap, &mut segment),
        Pattern::Crosshatch => {
            lines(d, turned(45.0), gap * 1.4, &mut segment);
            lines(d, turned(-45.0), gap * 1.4, &mut segment);
        }
        Pattern::Horizontal => lines(d, u, gap, &mut segment),
        Pattern::Vertical => lines(d, n, gap, &mut segment),
        Pattern::Grid => {
            lines(d, u, gap * 2.0, &mut segment);
            lines(d, n, gap * 2.0, &mut segment);
        }
        // Courses along `u`, their joints staggered half a brick from course to course.
        Pattern::Brick => {
            lines(d, u, gap, &mut segment);
            let ((a0, a1), (c0, c1)) = (span(u), span(n));
            if (a1 - a0) / gap * (c1 - c0) / gap > 40_000.0 {
                return;
            }
            let mut k = (c0 / gap).floor();
            while k * gap <= c1 {
                let stagger = if (k as i64).rem_euclid(2) == 0 { 0.0 } else { gap * 1.25 };
                let mut j = ((a0 - stagger) / (gap * 2.5)).floor();
                while j * gap * 2.5 + stagger <= a1 {
                    let from = u * (j * gap * 2.5 + stagger) + n * (k * gap);
                    segment(d, from, n, 0.0, gap);
                    j += 1.0;
                }
                k += 1.0;
            }
        }
        // Stipple: a dot every so often, each nudged its own way.
        Pattern::Concrete => {
            let ((a0, a1), (c0, c1)) = (span(u), span(n));
            let step = gap * 1.3;
            if (a1 - a0) / step * (c1 - c0) / step > 40_000.0 {
                return;
            }
            let dot = 0.8 / d.view.scale;
            let mut k = (c0 / step).floor();
            while k * step <= c1 {
                let mut j = (a0 / step).floor();
                while j * step <= a1 {
                    let h = crate::model::mix((j as i64 as u64).wrapping_mul(0x9E37) ^ (k as i64 as u64));
                    let (x, y) = ((h & 0xffff) as f64 / 65535.0, ((h >> 16) & 0xffff) as f64 / 65535.0);
                    let at = u * ((j + x) * step) + n * ((k + y) * step);
                    if geom::contains(&ring, at) {
                        d.line(&[at, at + u * dot], Pen::STIPPLE, color, false);
                    }
                    j += 1.0;
                }
                k += 1.0;
            }
        }
        // A batt's zigzag along the ring's longer way, touching its sides.
        Pattern::Insulation => {
            let (along, across) = if span(u).1 - span(u).0 >= span(n).1 - span(n).0 { (u, n) } else { (n, u) };
            let ((a0, a1), (c0, c1)) = (span(along), span(across));
            let wave = (c1 - c0).max(gap);
            if (a1 - a0) / wave > 5000.0 {
                return;
            }
            let mut i = 0.0;
            while a0 + i * wave / 2.0 <= a1 {
                let side = |i: f64| if (i as i64).rem_euclid(2) == 0 { c0 } else { c1 };
                let (p, q) =
                    (along * (a0 + i * wave / 2.0) + across * side(i), along * (a0 + (i + 1.0) * wave / 2.0) + across * side(i + 1.0));
                let len = p.dist(q);
                if len > 0.0 {
                    segment(d, p, (q - p).unit(), 0.0, len);
                }
                i += 1.0;
            }
        }
    }
}

/// Whether a reflected ceiling plan of `range` shows ceiling `c`: over its cut plane, some of a sloped one, and starting under
/// its top.
fn ceiling_seen(m: &Model, c: &Ceiling, range: &PlanRange, phase: Option<&str>) -> bool {
    // A build-up demolished whole in an earlier phase, not yet replaced, is not drawn
    // in this phase's ceiling plan as pre-existing: no outline, no tiles.
    if !m.ceiling_standing_at(c, phase) {
        return false;
    }
    let (low, high) = m.ceiling_heights_at(c, phase);
    range.cut < high && low <= range.top
}

/// The parts of the segment from `a` to `b` in none of `holes`.
fn clear_of<'a>(a: P2, b: P2, holes: impl Iterator<Item = &'a Vec<P2>>) -> Vec<(P2, P2)> {
    let (length, u) = (a.dist(b), (b - a).unit());
    let mut left: Vec<(f64, f64)> = vec![(0.0, length)];
    for (h0, h1) in holes.flat_map(|h| view3d::crossings(h, a, u)) {
        left = left.into_iter().flat_map(|(s0, s1)| [(s0, s1.min(h0)), (s0.max(h1), s1)]).filter(|(s0, s1)| s1 - s0 > TOL).collect();
    }
    left.into_iter().map(|(s0, s1)| (a + u * s0, a + u * s1)).collect()
}

/// A ceiling in its reflected ceiling plan: its outline and its openings', the holes shafts cut in
/// it, and with a grid, its tiles: lines a tile apart, stopping at the holes, from where its pattern starts, its middle unless laid.
#[allow(clippy::too_many_arguments)]
fn ceiling(
    d: &mut Drawing,
    m: &Model,
    look: &Look,
    id: Id,
    c: &Ceiling,
    no_fill: bool,
    omitted: Option<&std::collections::BTreeSet<Id>>,
    shafts_not_cutting: Option<&std::collections::BTreeSet<Id>>,
    divisions: &mut BTreeMap<Id, Vec<crate::model::OutlineRegion>>,
) {
    let slabs = m.ceiling_slabs_at(c, look.phase());
    // Its bottom layer's surface pattern, or the view's foreground and background.
    let material = m.ceiling_layers_at(c, look.phase()).last().and_then(|l| m.materials.get(&l.material));
    // The holes the voids of what is on its faces cut it with, where they are just over its underside (T16b).
    let cut_by = slab_holes(m, id, crate::hosting::FaceRole::Bottom, omitted);
    // The cells this plan draws, read once as a floor's are: the one
    // division every reader has, not the snapshot alone — a snapshot
    // written before the partition came down still names the two rooms it
    // divided, and the original boundary read against it diverged from
    // the cells drawn below. The original boundary stands outside every
    // cell with a composition of its own in this phase, the cell's
    // perimeter being the line drawn over its stretch; and where two
    // regions of the united room and one composition meet — cell, the
    // strip where the demolished wall stood, cell again, across the
    // pieces of the set — no line stands at all, not the regions'
    // perimeters, not a band's outline, not the original boundary where
    // it coincides with that meeting: those stretches are the demolished
    // wall's faces, and the ceiling is whole there.
    let own = Element::Ceiling(c.clone());
    let regions = crate::room_outline::regions_read(m, &own, id, look.phase());
    let internal = slab_internal_edges(m, id, look.phase(), regions.as_deref(), divisions);
    let boundary_lines: Vec<Vec<P2>> =
        crate::room_outline::boundary_outside_own_cells(m, &own, look.phase(), &c.boundary, regions.as_deref().unwrap_or(&[]))
            .iter()
            .flat_map(|ring| crate::room_outline::lines_outside_internal_edges(ring, &internal))
            .collect();
    let start = crate::fills::lock::ceiling_start(m, c);
    if !no_fill {
        for (face, rise) in &slabs {
            for piece in less_holes(m.less_shafts_excluding(face, *rise, shafts_not_cutting, &[]).0, &cut_by) {
                let replaced = override_patterns(d, m, std::slice::from_ref(&piece), false, (start, c.pattern_angle, c.pattern_scale));
                if !replaced && let Some(x) = material {
                    material_surface(d, m, x, &piece, INK, (start, c.pattern_angle, c.pattern_scale));
                }
            }
        }
    }
    for ring in boundary_lines.iter().chain(&c.openings).chain(&cut_by) {
        d.line(ring, BY_CATEGORY, INK, true);
    }
    // A layer demolished in this view's phase: washed and hatched over the whole face in the
    // demolished override, as a floor's is in plan, seen here from below.
    if let Some(style) = look.demolished().map(|o| &o.projection).filter(|s| !s.is_empty())
        && !m.ceiling_demolished_layers_at(c, look.phase()).is_empty()
    {
        let color = style.color.map_or(INK, |[r, g, b]| Rgb(r, g, b));
        let pen = style.weight.unwrap_or(Pen::PROJECTION);
        let wash = Rgb(
            ((u16::from(color.0) + 3 * u16::from(PAPER.0)) / 4) as u8,
            ((u16::from(color.1) + 3 * u16::from(PAPER.1)) / 4) as u8,
            ((u16::from(color.2) + 3 * u16::from(PAPER.2)) / 4) as u8,
        );
        for (face, rise) in &slabs {
            for piece in less_holes(m.less_shafts_excluding(face, *rise, shafts_not_cutting, &[]).0, &cut_by) {
                d.fill(std::slice::from_ref(&piece), wash);
                hatch(d, &piece, Pattern::Diagonal, P2(1.0, 0.0), color, 250.0, P2(0.0, 0.0));
            }
        }
        for ring in boundary_lines.iter().chain(&c.openings) {
            if style.dash.is_some() {
                d.dashed(ring, pen, color, true);
            } else {
                d.line(ring, pen, color, true);
            }
        }
    }
    // An underside layer new in this view's phase: washed and hatched over the face
    // in the new-work override, as a demolished one is, seen here from below. Only the
    // layer the plan sees paints the face. Regions with a composition of their own
    // repaint over this below.
    if let Some(style) = look.new_work().map(|o| &o.projection).filter(|s| !s.is_empty())
        && m.ceiling_layer_statuses_at(c, look.phase()).last() == Some(&crate::model::LayerStatus::New)
    {
        let color = style.color.map_or(INK, |[r, g, b]| Rgb(r, g, b));
        let pen = style.weight.unwrap_or(Pen::PROJECTION);
        let wash = Rgb(
            ((u16::from(color.0) + 3 * u16::from(PAPER.0)) / 4) as u8,
            ((u16::from(color.1) + 3 * u16::from(PAPER.1)) / 4) as u8,
            ((u16::from(color.2) + 3 * u16::from(PAPER.2)) / 4) as u8,
        );
        for (face, rise) in &slabs {
            for piece in less_holes(m.less_shafts_excluding(face, *rise, shafts_not_cutting, &[]).0, &cut_by) {
                d.fill(std::slice::from_ref(&piece), wash);
                hatch(d, &piece, Pattern::Diagonal, P2(1.0, 0.0), color, 250.0, P2(0.0, 0.0));
            }
        }
        for ring in boundary_lines.iter().chain(&c.openings) {
            if style.dash.is_some() {
                d.dashed(ring, pen, color, true);
            } else {
                d.line(ring, pen, color, true);
            }
        }
    }
    // The regions the rooms of this phase cut it into, as a floor's in plan: each
    // region's perimeter where a frontier stands, and a region with a composition
    // of its own in its bottom layer's surface, washed whole where that layer is
    // new or demolished in this phase, its band outlined by the same perimeter.
    if let Some(regions) = &regions {
        for region in regions {
            if region.boundary.len() < 3 {
                continue;
            }
            if region.has_own()
                && !no_fill
                && let Some(material) =
                    crate::room_outline::region_layers(m, &own, region, look.phase()).last().and_then(|l| m.materials.get(&l.material))
            {
                material_surface(d, m, material, &region.boundary, INK, (start, c.pattern_angle, c.pattern_scale));
            }
            let perimeter = crate::room_outline::lines_outside_internal_edges(&region.boundary, &internal);
            if region.has_own() {
                match crate::room_outline::region_statuses(m, &own, region, look.phase()).last() {
                    Some(crate::model::LayerStatus::Demolished) => status_band_lines(d, look.demolished(), &region.boundary, &perimeter),
                    Some(crate::model::LayerStatus::New) => status_band_lines(d, look.new_work(), &region.boundary, &perimeter),
                    _ => {}
                }
            }
            for line in &perimeter {
                d.line(line, BY_CATEGORY, INK, line.len() > 2);
            }
        }
    }
    // A sloped one's hips, valleys and ridges, and the edges of what is level in it, where it isn't open.
    if let Ok(Some(shape)) = m.ceiling_shape_at(c, look.phase()) {
        for (a, b) in &shape.creases {
            for (p, q) in clear_of(*a, *b, c.openings.iter().chain(&cut_by)) {
                d.line(&[p, q], BY_CATEGORY, INK, false);
            }
        }
        holes(d, m, look, &slabs, shafts_not_cutting, omitted, &[]);
        d.drawing(Some(id));
        // A grid of tiles hangs level: a sloped ceiling has none.
        return;
    }
    holes(d, m, look, &slabs, shafts_not_cutting, omitted, &[]);
    d.drawing(Some(id));
    if no_fill || pattern_style(d, false).is_some_and(|s| s.foreground.is_some()) {
        return;
    }
    let Some((lo, hi)) = bounds(&c.boundary) else { return };
    let grid = m.ceiling_grid_at(c, look.phase());
    if grid <= 0.0 || (hi.0 - lo.0).max(hi.1 - lo.1) / grid > 2000.0 {
        return;
    }
    let pieces: Vec<Vec<P2>> = slabs
        .iter()
        .flat_map(|(face, rise)| less_holes(m.less_shafts_excluding(face, *rise, shafts_not_cutting, &[]).0, &cut_by))
        .collect();
    let (sin, cos) = c.pattern_angle.to_radians().sin_cos();
    let part = std::mem::replace(&mut d.part, Part::Tiles);
    for across in [P2(cos, sin), P2(-sin, cos)] {
        let u = across.perp();
        let far = c.boundary.iter().map(|p| (*p - start).dot(across));
        let (a, b) = far.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| (a.min(x), b.max(x)));
        // The line over the middle of the ceiling, so its ends stand clear of it wherever its tiles start.
        let along = u * ((lo + hi) * 0.5 - start).dot(u);
        let n = ((a / grid).ceil() as i64, (b / grid).floor() as i64);
        for k in n.0..=n.1 {
            // A micron off the grid: a line along an edge between two pieces (where a hole cuts the
            // ceiling up) pairs with neither and would vanish.
            let from = start + along + across * (k as f64 * grid + 1e-3) - u * (hi - lo).length();
            for piece in &pieces {
                for (s0, s1) in view3d::crossings(piece, from, u) {
                    d.line(&[from + u * s0, from + u * s1], Pen::PROJECTION, INK, false);
                }
            }
        }
    }
    d.part(part);
}

/// The corners of the box around `ring`.
fn bounds(ring: &[P2]) -> Option<(P2, P2)> {
    let first = *ring.first()?;
    Some(ring.iter().fold((first, first), |(lo, hi), p| (P2(lo.0.min(p.0), lo.1.min(p.1)), P2(hi.0.max(p.0), hi.1.max(p.1)))))
}

/// The part of the segment from `p` to `q` inside the box from `lo` to `hi` (Liang-Barsky); its
/// ends as they were where they're inside.
pub(crate) fn clip(p: P2, q: P2, lo: P2, hi: P2) -> Option<(P2, P2)> {
    let d = q - p;
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for (pk, qk) in [(-d.0, p.0 - lo.0), (d.0, hi.0 - p.0), (-d.1, p.1 - lo.1), (d.1, hi.1 - p.1)] {
        if pk == 0.0 {
            if qk < 0.0 {
                return None;
            }
        } else if pk < 0.0 {
            t0 = t0.max(qk / pk);
        } else {
            t1 = t1.min(qk / pk);
        }
    }
    (t0 <= t1).then(|| (if t0 > 0.0 { p + d * t0 } else { p }, if t1 < 1.0 { p + d * t1 } else { q }))
}

/// Whether the segment from `p` to `q` passes through the box from `lo` to `hi`.
fn clips(p: (f32, f32), q: (f32, f32), lo: (f32, f32), hi: (f32, f32)) -> bool {
    let mm = |p: (f32, f32)| P2(f64::from(p.0), f64::from(p.1));
    clip(mm(p), mm(q), mm(lo), mm(hi)).is_some()
}

/// The part of a ring inside the box from `lo` to `hi`, side by side (Sutherland-Hodgman): exact
/// for the convex rings plans fill.
fn clip_ring(ring: &[(f32, f32)], lo: (f32, f32), hi: (f32, f32)) -> Vec<(f32, f32)> {
    let mut pts = ring.to_vec();
    // Each side of the box: which coordinate, where, and whether inside lies above it.
    for (x, bound, above) in [(true, lo.0, true), (true, hi.0, false), (false, lo.1, true), (false, hi.1, false)] {
        let at = |p: (f32, f32)| if x { p.0 } else { p.1 };
        let inside = |p: (f32, f32)| if above { at(p) >= bound } else { at(p) <= bound };
        let cross = |a: (f32, f32), b: (f32, f32)| {
            let t = (bound - at(a)) / (at(b) - at(a));
            (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
        };
        let n = pts.len();
        let mut kept = Vec::with_capacity(n + 4);
        for i in 0..n {
            let (a, b) = (pts[(i + n - 1) % n], pts[i]);
            match (inside(a), inside(b)) {
                (true, true) => kept.push(b),
                (true, false) => kept.push(cross(a, b)),
                (false, true) => kept.extend([cross(a, b), b]),
                (false, false) => {}
            }
        }
        pts = kept;
    }
    pts
}

/// A view fitting `pts` into the image, leaving the margin free: see [`fit_by`].
fn fit(pts: &[P2], width: u32, height: u32, n: f64) -> View {
    let lo = pts.iter().fold(P2(f64::MAX, f64::MAX), |a, p| P2(a.0.min(p.0), a.1.min(p.1)));
    let hi = pts.iter().fold(P2(f64::MIN, f64::MIN), |a, p| P2(a.0.max(p.0), a.1.max(p.1)));
    let (lo, hi) = if pts.is_empty() { (P2(-5000.0, -5000.0), P2(5000.0, 5000.0)) } else { (lo, hi) };
    fit_by(|_| [lo, hi], width, height, n)
}

/// A view fitting what `extent` says is shown at a scale (px per mm) into the image, leaving the margin free: `MARGIN` px
/// round it, and as many times that as the annotation of a view at 1 : `n` is bigger than on screen ([`annotation_of`]), which
/// would otherwise outgrow it. The annotation's size and so the margin follow the scale the view comes out at, so that is
/// found by halving: the largest scale at which the view and its margin fit.
fn fit_by(extent: impl Fn(f64) -> [P2; 2], width: u32, height: u32, n: f64) -> View {
    let fits = |scale: f64| {
        let [lo, hi] = extent(scale);
        let room = |px: u32| (f64::from(px) - 2.0 * MARGIN * f64::from(annotation_of(n, scale)).max(1.0)).max(1.0);
        (hi.0 - lo.0).max(1000.0) * scale <= room(width) && (hi.1 - lo.1).max(1000.0) * scale <= room(height)
    };
    // A view is at least a metre across, so no scale is past a pixel to the mm of the image's smaller side.
    let (mut fits_at, mut too_big) = (0.0, f64::from(width.min(height).max(1)) / 1000.0);
    for _ in 0..48 {
        let mid = (fits_at + too_big) / 2.0;
        *(if fits(mid) { &mut fits_at } else { &mut too_big }) = mid;
    }
    let [lo, hi] = extent(fits_at);
    View { angle: 0.0, scale: fits_at, cx: (lo.0 + hi.0) / 2.0, cy: (lo.1 + hi.1) / 2.0, width, height }
}

/// A toposolid's cut pieces in a section (`rings`, each `[along, z]` from the line's `start` along `u`), filled layer by
/// layer in its type's materials' cut patterns, a thin line between each two. The layers lie down from the ground's own
/// top there, each as thick as its type says, so a piece an excavation or a sub-division cut out of the ground shows the
/// layers it lies in; under a variable layer, or over a flat bottom, the layers under the one that takes up the height
/// lie up from the level underside. The patterns are laid in the view's frame, so they run on unbroken across the top's
/// folds.
fn ground_layers(d: &mut Drawing, m: &Model, t: &crate::model::Toposolid, rings: &[Vec<P2>], start: P2, u: P2) {
    use crate::model::Variable;
    let layers = m.type_layers("toposolid", &t.type_name);
    let total: f64 = layers.iter().map(|l| l.thickness).sum();
    if layers.is_empty() || total <= 0.0 {
        return;
    }
    // The ground's own top: a sub-division's is its toposolid's, raised by its offset.
    let tops = crate::site::topo::whole_top(m, t);
    let lift = if t.host.is_some() { t.offset } else { 0.0 };
    let ground = t.host.and_then(|h| match m.elements.get(h) {
        Some(Element::Toposolid(host)) => Some(host),
        _ => None,
    });
    let of = ground.unwrap_or(t);
    // What keeps the bottom level, and so which layer takes up the height: the variable one, or over a flat bottom of
    // its own the lowest.
    let level =
        if t.host.is_some() { None } else { of.flat_bottom.map(crate::walls::Plane::flat).or(m.toposolid_under(of).map(|(p, _)| p)) };
    let variable = match (m.toposolid_under(t), t.flat_bottom, layers.last()) {
        (Some((_, v)), _, _) => Some(v),
        (None, Some(_), Some(last)) if t.host.is_none() => {
            Some(Variable { index: layers.len() - 1, above: total - last.thickness, thickness: last.thickness, below: 0.0 })
        }
        _ => None,
    };
    for r in rings {
        let (s0, s1) = r.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), q| (lo.min(q.0), hi.max(q.0)));
        if s1 - s0 <= 1e-6 {
            continue;
        }
        let plan = |s: f64| start + u * s;
        let mid = plan((s0 + s1) / 2.0);
        let Some((_, plane)) = tops.iter().find(|(ring, _)| crate::site::ground::in_convex(ring, mid)) else { continue };
        // The top, and where each layer starts under it, at each end of the piece: straight between them.
        let ends = [s0, s1].map(|s| {
            let top = plane.at(plan(s)) + lift;
            let depth = level.map_or(total, |under| (top - under.at(plan(s))).max(total));
            let down = Variable::bounds(variable, layers, depth);
            (top, down)
        });
        let line = |k: usize, s: f64| {
            let at = |(top, down): &(f64, Vec<f64>)| top - down.get(k).copied().unwrap_or(0.0);
            let (a, b) = (at(&ends[0]), at(&ends[1]));
            a + (b - a) * (s - s0) / (s1 - s0)
        };
        // What of the piece stands over the ground's own top: fill brought in under what it is filled under, in the type's
        // structural layers from the fill's own top down (`topo::fill_layers`).
        let over_top = geom::clip(r, |q| q.1 - line(0, q.0));
        if over_top.len() >= 3 && geom::area(&over_top).abs() > 1e-6 && !t.filled_under.is_empty() {
            fill_layers_cut(d, m, layers, variable, &over_top, &|s| line(0, s));
        }
        for (k, layer) in layers.iter().enumerate() {
            // Between its own top line and the next layer's; the lowest runs down to whatever the piece's bottom is.
            let under_top = geom::clip(r, |q| line(k, q.0) - q.1);
            let part = if k + 1 < layers.len() { geom::clip(&under_top, |q| q.1 - line(k + 1, q.0)) } else { under_top };
            if part.len() < 3 || geom::area(&part).abs() < 1e-6 {
                continue;
            }
            let room = (line(k, s0) - line(k + 1, s0)).abs().min((line(k, s1) - line(k + 1, s1)).abs()).max(layer.thickness) * d.view.scale;
            cut_layer(d, m, layer, &part, P2(1.0, 0.0), room);
            if k > 0 {
                let on: Vec<f64> = part.iter().filter(|q| (q.1 - line(k, q.0)).abs() < 1e-6).map(|q| q.0).collect();
                let (a, b) = on.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), s| (lo.min(*s), hi.max(*s)));
                if b - a > 1e-6 {
                    d.part(Part::Pattern);
                    d.line(&[P2(a, line(k, a)), P2(b, line(k, b))], Pen::PROJECTION, INK, false);
                    d.part(Part::Cut);
                }
            }
        }
    }
}

/// The fill of a toposolid's piece in a section, `ring` (`[along, z]`), standing on the ground's top `ground` (its height
/// along): in the structural layers of `layers` ([`crate::site::topo::fill_layers`]), from the fill's top down each as thick
/// as it says, the variable one among them (else the lowest) taking up its height, a thin line between each two. A piece
/// with no top edge to measure from (not four-cornered) is filled whole in the lowest of them.
fn fill_layers_cut(
    d: &mut Drawing,
    m: &Model,
    layers: &[Layer],
    variable: Option<crate::model::Variable>,
    ring: &[P2],
    ground: &dyn Fn(f64) -> f64,
) {
    let band = crate::site::topo::fill_layers(layers);
    let Some(filling) = layers.get(band.clone()).filter(|f| !f.is_empty()) else { return };
    // The variable layer among the fill's, counted from its first; else the lowest, as the 3D view lays them.
    let k = variable.filter(|v| band.contains(&v.index)).map_or(filling.len().saturating_sub(1), |v| v.index - band.start);
    let sum = |ls: &[Layer]| ls.iter().map(|l| l.thickness).sum::<f64>();
    let v = Some(crate::model::Variable {
        index: k,
        above: filling.get(..k).map_or(0.0, sum),
        thickness: filling.get(k).map_or(0.0, |l| l.thickness),
        below: filling.get(k + 1..).map_or(0.0, sum),
    });
    let Some([a0, b0, b1, a1]) = quad(ring) else {
        if let Some(last) = filling.last() {
            cut_layer(d, m, last, ring, P2(1.0, 0.0), f64::INFINITY);
        }
        return;
    };
    let (s0, s1) = (a0.0, b0.0);
    if s1 - s0 <= 1e-6 {
        return;
    }
    // The fill's top at each end, and where each of its layers starts under it.
    let ends = [(a1.1, s0), (b1.1, s1)].map(|(top, s)| (top, crate::model::Variable::bounds(v, filling, (top - ground(s)).max(0.0))));
    let line = |k: usize, s: f64| {
        let at = |(top, down): &(f64, Vec<f64>)| top - down.get(k).copied().unwrap_or(0.0);
        let (a, b) = (at(&ends[0]), at(&ends[1]));
        a + (b - a) * (s - s0) / (s1 - s0)
    };
    for (k, layer) in filling.iter().enumerate() {
        let under_top = geom::clip(ring, |q| line(k, q.0) - q.1);
        let part = if k + 1 < filling.len() { geom::clip(&under_top, |q| q.1 - line(k + 1, q.0)) } else { under_top };
        if part.len() < 3 || geom::area(&part).abs() < 1e-6 {
            continue;
        }
        let room = (line(k, s0) - line(k + 1, s0)).abs().min((line(k, s1) - line(k + 1, s1)).abs()).max(layer.thickness) * d.view.scale;
        cut_layer(d, m, layer, &part, P2(1.0, 0.0), room);
        if k > 0 {
            let on: Vec<f64> = part.iter().filter(|q| (q.1 - line(k, q.0)).abs() < 1e-6).map(|q| q.0).collect();
            let (a, b) = on.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), s| (lo.min(*s), hi.max(*s)));
            if b - a > 1e-6 {
                d.part(Part::Pattern);
                d.line(&[P2(a, line(k, a)), P2(b, line(k, b))], Pen::PROJECTION, INK, false);
                d.part(Part::Cut);
            }
        }
    }
}

/// A slab's cut piece in a section as its four corners, `[a0, b0, b1, a1]`: its bottom from left to right, then its top from
/// right to left, as an uncut slab's comes. One a void cut (a mesh's slice, its points in any order, with points along its
/// edges) is taken to its corners when it has two upright sides; a recess's or any other shape has none, and its layers are
/// not drawn.
fn quad(r: &[P2]) -> Option<[P2; 4]> {
    if let &[a0, b0, b1, a1] = r
        && a0.0 < b0.0
        && (a0.0 - a1.0).abs() < 1e-6
        && (b0.0 - b1.0).abs() < 1e-6
    {
        return Some([a0, b0, b1, a1]);
    }
    let n = r.len();
    let corners: Vec<P2> = (0..n)
        .filter(|&i| {
            let (a, b, c) = (r[(i + n - 1) % n], r[i], r[(i + 1) % n]);
            (b - a).cross(c - b).abs() > 1e-6 * (b - a).length().max(1.0) * (c - b).length().max(1.0)
        })
        .map(|i| r[i])
        .collect();
    // As it was before any void: four points in the order an uncut slab's come.
    let as_given = || if let &[a0, b0, b1, a1] = r { Some([a0, b0, b1, a1]) } else { None };
    let &[_, _, _, _] = corners.as_slice() else { return as_given() };
    let mut by_x = corners;
    by_x.sort_by(|p, q| p.0.total_cmp(&q.0));
    let (l, h) = (by_x[0..2].to_vec(), by_x[2..4].to_vec());
    if (l[0].0 - l[1].0).abs() > 1e-3 || (h[0].0 - h[1].0).abs() > 1e-3 || h[0].0 - l[0].0 < 1e-6 {
        return as_given();
    }
    let low = |v: &[P2]| if v[0].1 < v[1].1 { (v[0], v[1]) } else { (v[1], v[0]) };
    let ((a0, a1), (b0, b1)) = (low(&l), low(&h));
    Some([a0, b0, b1, a1])
}

/// Where the cut plane at height `cut` passes through `voids` in a wall along `axis` with faces `ext` and `int` off it: the
/// wall cleared there, inside its faces (and `past` beyond them, where the outlines' outer halves are), so a void deeper than
/// the wall clears no more than the wall; its edges across the wall, the jambs.
fn wall_voids(d: &mut Drawing, axis: &Axis, (ext, int): (f64, f64), past: f64, voids: &[Vec<[view3d::P3; 3]>], cut: f64, paint_gap: bool) {
    let off = |q: P2| axis.project(q).1;
    for ring in voids.iter().flat_map(|v| view3d::level_slice(v, cut)) {
        if paint_gap {
            let clear = void_gap(axis, (ext, int), past, &ring);
            if clear.len() >= 3 {
                d.fill(&[clear], PAPER);
            }
        }
        let inside = void_gap(axis, (ext, int), 0.0, &ring);
        // An edge along a face is the face's; one across the wall, from face to face, is a jamb (F10: a ring whose jambs
        // ran straight from one face to the other lost them).
        let on = |q: P2, face: f64| (off(q) - face).abs() < 1e-6;
        for (a, b) in geom::ring_edges(&inside) {
            let along = (on(a, ext) && on(b, ext)) || (on(a, int) && on(b, int));
            if inside.len() >= 3 && !along {
                d.line(&[a, b], Pen::HEAVY, INK, false);
            }
        }
    }
}

/// The reveals of wall `id` a plan's cut shows: its vertical ones, none at Coarse.
fn plan_reveals(m: &Model, id: Id, detail: Detail, index: Option<&walls::Index>) -> Vec<Vec<[view3d::P3; 3]>> {
    let Some(w) = m.wall(id).filter(|w| detail != Detail::Coarse && !w.reveals.is_empty()) else { return Vec::new() };
    let upright = w.reveals.iter().filter(|r| r.vertical);
    upright.filter_map(|r| walls::sweeps::reveals::cutter(m, id, w, r, index).ok()).collect()
}

/// What covers a point besides the cut, for [`below_cut`], and the edges where that cover starts and stops.
type Cover<'a> = (&'a dyn Fn(P2) -> bool, &'a [(P2, P2)]);

/// The most triangles [`below_cut`] looks at in all: past them, each form's outline stands for what is below the cut.
const MAX_BELOW: usize = 600;

/// What `pieces` (each with a part below height `cut`) show below it, seen from above (F10b): for each, the edges of what it
/// covers in plan below the cut (its triangles clipped there and laid flat), but where the cut (`cut_rings`, and what `over`
/// says covers a point: the wall cut round the opening) or the part below the cut of a piece reaching higher covers both
/// sides of it. An edge is the shadow's where one side of it is in the
/// shadow and the other not, so the triangles a cut leaves split along a face draw nothing between them.
fn below_cut(
    pieces: &[(usize, &crate::family::Piece)],
    cut_rings: &[Vec<P2>],
    (over, over_edges): Cover,
    cut: f64,
) -> Vec<(usize, P2, P2)> {
    let shadows: Vec<(Vec<[P2; 3]>, f64)> = pieces
        .iter()
        .map(|(_, p)| {
            let tris = below_tris(&p.tris, cut);
            let top = tris.iter().flatten().map(|q| q[2]).fold(f64::NEG_INFINITY, f64::max);
            let flat = tris.iter().map(|t| t.map(|q| P2(q[0], q[1]))).filter(|t| (t[1] - t[0]).cross(t[2] - t[0]).abs() > 1e-6).collect();
            (flat, top)
        })
        .collect();
    let mut out = Vec::new();
    if shadows.iter().map(|(t, _)| t.len()).sum::<usize>() > MAX_BELOW {
        // Too many to sort out: each one's outline, as a component's is drawn.
        for &(i, p) in pieces {
            out.extend(geom::ring_edges(&p.outline).map(|(a, b)| (i, a, b)));
        }
        return out;
    }
    let inside = |tris: &[[P2; 3]], q: P2| {
        tris.iter().any(|t| {
            let (d0, d1, d2) = ((t[1] - t[0]).cross(q - t[0]), (t[2] - t[1]).cross(q - t[1]), (t[0] - t[2]).cross(q - t[2]));
            (d0 > 0.0 && d1 > 0.0 && d2 > 0.0) || (d0 < 0.0 && d1 < 0.0 && d2 < 0.0)
        })
    };
    let mut seen: std::collections::HashSet<[i64; 4]> = std::collections::HashSet::new();
    // What an edge is split at, where it meets or crosses one: every piece's edges, the cut's and what `over` covers from.
    let splits: Vec<(P2, P2)> = shadows
        .iter()
        .flat_map(|(t, _)| t.iter().flat_map(|t| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])]))
        .chain(cut_rings.iter().flat_map(|r| geom::ring_edges(r)))
        .chain(over_edges.iter().copied())
        .collect();
    for (i, (tris, top)) in shadows.iter().enumerate() {
        let covered = |q: P2| {
            over(q)
                || cut_rings.iter().any(|r| r.len() >= 3 && geom::contains(r, q))
                || shadows.iter().enumerate().any(|(j, (other, t))| j != i && *t > top + 1e-6 && inside(other, q))
        };
        let edges: Vec<(P2, P2)> = tris.iter().flat_map(|t| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])]).collect();
        for &(a, b) in &edges {
            let len = a.dist(b);
            if len < 1e-6 {
                continue;
            }
            let u = (b - a) * (1.0 / len);
            // Split where another edge meets it or crosses it, so each piece of it is the shadow's edge or not along it.
            let mut at = vec![0.0, len];
            for &(c, e) in &splits {
                for q in [c, e] {
                    let s = (q - a).dot(u);
                    if s > 1e-6 && s < len - 1e-6 && (q - a).cross(u).abs() < 1e-6 {
                        at.push(s);
                    }
                }
                let v = e - c;
                let den = u.cross(v);
                if den.abs() > 1e-12 {
                    let s = (c - a).cross(v) / den;
                    let r = (c - a).cross(u) / den;
                    if s > 1e-6 && s < len - 1e-6 && (-1e-9..=1.0 + 1e-9).contains(&r) {
                        at.push(s);
                    }
                }
            }
            at.sort_by(f64::total_cmp);
            at.dedup_by(|x, y| (*x - *y).abs() < 1e-6);
            let n = u.perp() * 0.05;
            for w in at.windows(2) {
                let (p, q) = (a + u * w[0], a + u * w[1]);
                let mid = (p + q) * 0.5;
                let (left, right) = (mid + n, mid - n);
                // Not the shadow's edge, covered on both sides, or where the cut's line is drawn already.
                let on_cut = cut_rings.iter().any(|r| geom::ring_edges(r).any(|(c, e)| geom::dist_to_segment(mid, c, e) < 0.1));
                if inside(tris, left) == inside(tris, right) || (covered(left) && covered(right)) || on_cut {
                    continue;
                }
                let key = |x: P2| [(x.0 * 1e3).round() as i64, (x.1 * 1e3).round() as i64];
                let (kp, kq) = (key(p), key(q));
                let k = if kp < kq { [kp[0], kp[1], kq[0], kq[1]] } else { [kq[0], kq[1], kp[0], kp[1]] };
                if seen.insert(k) {
                    out.push((pieces[i].0, p, q));
                }
            }
        }
    }
    out
}

/// The part of the triangles `tris` below height `cut`: each clipped there, cut into triangles again.
fn below_tris(tris: &[[view3d::P3; 3]], cut: f64) -> Vec<[view3d::P3; 3]> {
    let mut out = Vec::new();
    for t in tris {
        let mut poly: Vec<view3d::P3> = Vec::with_capacity(4);
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            if a[2] <= cut {
                poly.push(a);
            }
            if (a[2] < cut) != (b[2] < cut) && (a[2] - b[2]).abs() > 1e-12 {
                let s = (cut - a[2]) / (b[2] - a[2]);
                poly.push(std::array::from_fn(|i| a[i] + (b[i] - a[i]) * s));
            }
        }
        for k in 1..poly.len().saturating_sub(1) {
            out.push([poly[0], poly[k], poly[k + 1]]);
        }
    }
    out
}

fn void_gap(axis: &Axis, (ext, int): (f64, f64), past: f64, ring: &[P2]) -> Vec<P2> {
    let off = |q: P2| axis.project(q).1;
    geom::clip(&geom::clip(ring, |q| ext + past - off(q)), |q| off(q) - (int - past))
}

/// Clear a little past the faces, where the outlines' outer halves are; along an arc, an arc.
fn opening_gap(axis: &Axis, (s0, s1): (f64, f64), (ext, int): (f64, f64), past: f64) -> Vec<P2> {
    axis.points(s0, s1, int - past).into_iter().chain(axis.points(s1, s0, ext + past)).collect()
}

/// The gaps that must be cut out of their host's ink instead of painted over paper.
fn outline_gaps(
    m: &Model,
    elements: &[(Id, &Element)],
    look: &Look,
    cut: f64,
    past: f64,
    omitted: &std::collections::BTreeSet<Id>,
    detail: Detail,
) -> std::collections::BTreeMap<Id, Vec<Vec<P2>>> {
    let mut gaps = std::collections::BTreeMap::<Id, Vec<Vec<P2>>>::new();
    for &(id, e) in elements {
        if omitted.contains(&id) {
            continue;
        }
        let (host, wall, voids) = match e {
            Element::Door(o) | Element::Window(o) => {
                let Some(host) = m.elements.id(o.host).filter(|id| look.no_fill(*id, true)) else { continue };
                let Some(w) = m.wall(o.host).filter(|w| m.spans(w, cut)) else { continue };
                let Some(h) = m.opening_hole(e, cut) else { continue };
                let voids = if o.family.is_some() { m.opening_voids_in_phase(e, look.phase()) } else { Vec::new() };
                if voids.is_empty() {
                    let gap = opening_gap(&Axis::of(w), (h.s0, h.s1), walls::faces_at_in_phase(m, w, Some(cut), look.phase()), past);
                    gaps.entry(host).or_default().extend(walls::convex_pieces(&gap));
                }
                (host, w, voids)
            }
            Element::Wall(w) if look.no_fill(id, true) && look.shows(id) && m.spans(w, cut) => {
                let hosted = m.hosted_voids(id).into_iter().filter(|(by, _)| !omitted.contains(by)).flat_map(|(_, voids)| voids);
                (id, w, hosted.chain(plan_reveals(m, id, detail, None)).collect())
            }
            _ => continue,
        };
        let axis = Axis::of(wall);
        let faces = walls::faces_at_in_phase(m, wall, Some(cut), look.phase());
        for ring in voids.iter().flat_map(|v| view3d::level_slice(v, cut)) {
            gaps.entry(host).or_default().extend(walls::convex_pieces(&void_gap(&axis, faces, past, &ring)));
        }
    }
    gaps
}

/// A door or window the cut plane at height `cut` passes through: a gap in the wall, jambs, and
/// a leaf with its swing, or glass. With `picks` (a family's plan), a family's forms are kept there as the plan
/// sees them, each with the strokes it is drawn with: what of it lies below the cut and outside the wall, and where it is cut.
#[allow(clippy::too_many_arguments)]
fn opening(
    d: &mut Drawing,
    m: &Model,
    e: &Element,
    o: &Opening,
    w: &Wall,
    cut: f64,
    reach: (f64, f64),
    shown: bool,
    hides: &dyn Fn(&str) -> bool,
    paint_gap: bool,
    phase: Option<&str>,
    picks: Option<&mut DisplayedForms>,
) {
    let Some(h) = walls::hole_in_phase(m, w, e, o, phase).filter(|h| h.bottom <= cut && cut < h.top) else { return };
    // A slanted wall's faces where the plane cuts it, of the composition in force there.
    let (axis, (ext, int)) = (Axis::of(w), walls::faces_at_in_phase(m, w, Some(cut), phase));
    let (s0, s1) = (h.s0, h.s1);
    let past = 3.0 / d.view.scale;
    // The opening is the wall's: a hidden door or window leaves it, outlined, owned by no one.
    let owner = d.owner;
    if !shown {
        d.own(None);
    }
    // Of a family whose voids cut the wall: where the cut plane passes through them, inside the wall's faces (a void deeper
    // than the wall clears no more than the wall), its edges across the wall the jambs.
    let voids = if o.family.is_some() { m.opening_voids_in_phase(e, phase) } else { Vec::new() };
    if voids.is_empty() {
        if paint_gap {
            d.fill(&[opening_gap(&axis, (s0, s1), (ext, int), past)], PAPER);
        }
        for s in [s0, s1] {
            d.line(&[axis.at(s, int), axis.at(s, ext)], Pen::HEAVY, INK, false);
        }
    } else {
        wall_voids(d, &axis, (ext, int), past, &voids, cut, paint_gap);
    }
    d.own(owner);
    if !shown {
        return;
    }
    // Of a family: the forms the cut plane passes through, outlined, and the lines of its symbols (a door's swing). A form
    // with Visibility Settings is drawn where they say (F8); one without, as before, at Medium and Fine.
    if o.family.is_some() {
        let detail = d.detail;
        let drawn = |p: &crate::family::Piece| match p.vis {
            Some(v) => v.in_plan(detail, true),
            None => detail != Detail::Coarse,
        };
        // Where it is cut, as the plane cuts it (F10: a frame extruded across the wall is cut as its two jambs, not
        // outlined whole); its outline where the cut finds no ring.
        let pieces = m.opening_pieces_in_phase(e, phase);
        let mut cut_rings: Vec<Vec<P2>> = Vec::new();
        // Kept for `picks`: each piece's strokes, and the regions where it is cut.
        let mut strokes = picks.is_some().then(|| vec![Vec::new(); pieces.len()]);
        let mut caps = picks.is_some().then(|| vec![Vec::new(); pieces.len()]);
        for (i, piece) in pieces.iter().enumerate().filter(|(_, p)| p.bottom <= cut && cut < p.top && drawn(p)) {
            // An open skin the plane crosses has no outline of its own there: its outline instead. Where the plane meets
            // none of it (between two closed parts of it), nothing is cut, and what lies below is seen.
            let Some(outlines) = view3d::level_outlines(&piece.tris, cut) else {
                d.line(&piece.outline, BY_CATEGORY, INK, true);
                if let (Some(strokes), Some(caps)) = (&mut strokes, &mut caps) {
                    strokes[i].extend(geom::ring_edges(&piece.outline));
                    caps[i].push(piece.outline.clone());
                }
                cut_rings.push(piece.outline.clone());
                continue;
            };
            let rings = view3d::regions(&outlines);
            // Drawn by its outlines (a frame's cut round its opening is two rings, not the pieces it is covered by); what
            // it covers by its regions.
            for ring in outlines {
                d.line(&ring, BY_CATEGORY, INK, true);
                if let Some(strokes) = &mut strokes {
                    strokes[i].extend(geom::ring_edges(&ring));
                }
            }
            if let Some(caps) = &mut caps {
                caps[i].extend(rings.iter().cloned());
            }
            cut_rings.extend(rings);
        }
        d.part(Part::Projection);
        // What lies below the cut plane (F10b: a sill member, the frame's lower rail between its jambs), seen from it in
        // projection, as walls below the cut are: each form's outline there, but where the cut or a higher form covers it.
        // Nothing above the cut is drawn.
        let seen = |p: &crate::family::Piece| match p.vis {
            Some(v) => v.in_plan(detail, p.bottom <= cut && cut < p.top),
            None => detail != Detail::Coarse,
        };
        let below: Vec<(usize, &crate::family::Piece)> =
            pieces.iter().enumerate().filter(|(_, p)| p.bottom < cut - 1e-6 && seen(p)).collect();
        // The wall cut round the opening covers what lies under it: within its faces, but where the opening clears it.
        let void_rings: Vec<Vec<P2>> = voids.iter().flat_map(|v| view3d::level_slice(v, cut)).collect();
        let (lo, hi) = (ext.min(int), ext.max(int));
        let wall_covers = |q: P2| {
            let (s, off) = axis.project(q);
            let cleared = if voids.is_empty() { s0 < s && s < s1 } else { void_rings.iter().any(|r| r.len() >= 3 && geom::contains(r, q)) };
            lo < off && off < hi && !cleared
        };
        // Where the wall's cover starts and stops: its faces, and the opening's sides or its voids' slices.
        let mut edges: Vec<(P2, P2)> = Vec::new();
        for off in [ext, int] {
            let face = axis.points(0.0, axis.length(), off);
            edges.extend(face.windows(2).map(|w| (w[0], w[1])));
        }
        if voids.is_empty() {
            edges.extend([s0, s1].map(|s| (axis.at(s, int), axis.at(s, ext))));
        } else {
            edges.extend(void_rings.iter().flat_map(|r| geom::ring_edges(r)));
        }
        for (i, a, b) in below_cut(&below, &cut_rings, (&wall_covers, &edges), cut) {
            d.line(&[a, b], BY_CATEGORY, INK, false);
            if let Some(strokes) = &mut strokes {
                strokes[i].push((a, b));
            }
        }
        // What the plan sees of each form: below the cut, less the wall round the opening (where the opening or its voids
        // don't clear it), and its cut's regions at the cut.
        if let (Some(picks), Some(strokes), Some(caps)) = (picks, strokes, caps) {
            let strip = |from: f64, to: f64| axis.points(from, to, ext).into_iter().chain(axis.points(to, from, int)).collect::<Vec<_>>();
            let wall = vec![strip(0.0, axis.length())];
            let wall = if voids.is_empty() {
                walls::minus(&wall, &strip(s0, s1))
            } else {
                void_rings.iter().fold(wall, |parts, ring| walls::minus(&parts, ring))
            };
            for ((mut piece, strokes), caps) in pieces.into_iter().zip(strokes).zip(caps) {
                if !seen(&piece) || piece.bottom > cut {
                    continue;
                }
                piece.tris = crate::family::views::exposed_below(below_tris(&piece.tris, cut), &wall);
                for r in caps {
                    piece.tris.extend(geom::triangulate(&r).into_iter().map(|t| t.map(|k| [r[k].0, r[k].1, cut])));
                }
                picks.push_plan(piece, strokes);
            }
        }
        // Each in its subcategory, which the view may hide (Doors > Opening: the swing) or draw its own way.
        // Their fills first, under every line of them.
        tagged_marks(d, m, m.opening_marks_in_phase(e, detail, phase), hides);
        // Its family's model lines (FE-15) that reach from the plan's view depth to its cut (`reach`), as a component's do,
        // each in its subcategory as a mark is.
        for ([a, b], sub) in m.opening_model_lines_in_phase(e, detail, phase) {
            if sub.is_some_and(hides) || a[2].min(b[2]) > reach.1 + TOL || a[2].max(b[2]) < reach.0 - TOL {
                continue;
            }
            d.sub(sub);
            d.line(&[P2(a[0], a[1]), P2(b[0], b[1])], BY_CATEGORY, INK, false);
        }
        d.sub(None);
        d.part(Part::Cut);
        return;
    }
    if d.detail == Detail::Coarse {
        return;
    }
    if matches!(e, Element::Door(_)) {
        if m.opening_type_in_phase(e, phase).and_then(|t| t.operation).is_some_and(crate::model::Operation::industrial) {
            // Identical panel footprints are drawn once, cut in preference to seen or overhead equipment.
            let mut outlines: Vec<(Vec<P2>, u8)> = Vec::new();
            for piece in m.opening_pieces_in_phase(e, phase) {
                let how = if piece.bottom <= cut && cut < piece.top {
                    0
                } else if piece.top <= cut {
                    1
                } else {
                    2
                };
                if let Some((_, previous)) = outlines.iter_mut().find(|(ring, _)| *ring == piece.outline) {
                    *previous = (*previous).min(how);
                } else {
                    outlines.push((piece.outline, how));
                }
            }
            for (ring, how) in outlines {
                if how > 0 {
                    d.part(Part::Projection);
                }
                if how == 2 {
                    d.dashed(&ring, BY_CATEGORY, INK, true);
                } else {
                    d.line(&ring, BY_CATEGORY, INK, true);
                }
                d.part(Part::Cut);
            }
            return;
        }
        // Swinging to the wall's left (its exterior side), or flipped, its right; hung on the jamb
        // toward its start, or flipped, its end.
        let side = if o.flip_facing { int } else { ext };
        let (hinge, free) = if o.flip_hand { (s1, s0) } else { (s0, s1) };
        let pivot = axis.at(hinge, side);
        let out = axis.tangent(hinge).perp() * if o.flip_facing { -1.0 } else { 1.0 };
        let shut = axis.at(free, side);
        let open = pivot + out * pivot.dist(shut);
        // The leaf open and what it sweeps: Doors > Opening, as a family door's swing.
        if !hides("dooropening") {
            d.sub(Some("dooropening"));
            d.line(&[pivot, open], BY_CATEGORY, INK, false);
            // What the leaf sweeps is seen, not cut.
            d.part(Part::Projection);
            d.line(&arc(pivot, open, shut, 24), BY_CATEGORY, INK, false);
            d.part(Part::Cut);
            d.sub(None);
        }
    } else {
        for across in [int, (ext + int) / 2.0, ext] {
            d.line(&axis.points(s0, s1, across), Pen::PROJECTION, INK, false);
        }
    }
}

use crate::model::PlanPart as Shown;

/// How a storey of a stair is drawn in a plan: what is under the break mark and what is over it, whether the mark is
/// drawn, the dashes of a full line (none: unbroken) and of a hidden one, and the fill of what is in full lines.
struct StairLook<'a> {
    below: Shown,
    above: Shown,
    mark: bool,
    full: Option<&'a crate::lines::LineStyle>,
    hidden: Option<&'a crate::lines::LineStyle>,
    fill: Option<&'a crate::fills::FillPattern>,
    /// Whether its treads are numbered.
    numbers: bool,
    /// What the view does with each of its parts.
    subs: &'a StairSubs,
}

/// What a view does with a stair's subcategories ([`crate::graphics::STAIR_SUBS`]): each hidden, or drawn as its override
/// says; and how stairs show in its plan, where it sets that over their types.
#[derive(Default)]
pub(crate) struct StairSubs {
    hidden: [bool; 9],
    paint: [Option<crate::graphics::Override>; 9],
    ways: Option<crate::model::PlanShows>,
    /// Which of a railing's parts' subcategories ([`crate::graphics::RAILING_SUBS`]) it hides.
    railing: [bool; 4],
    fade: crate::graphics::Fade,
}

impl StairSubs {
    /// As view `key` has them.
    pub(crate) fn of(m: &Model, key: impl Key) -> StairSubs {
        let fade = crate::graphics::Fade::of(m);
        let Some(own) = crate::graphics::graphics_of(m, key) else { return StairSubs { fade, ..StairSubs::default() } };
        let g = own.resolved(m);
        let mut out = StairSubs { ways: g.stairs, fade, ..StairSubs::default() };
        for (i, sub) in crate::graphics::STAIR_SUBS.iter().enumerate() {
            out.hidden[i] = g.hides(sub);
            out.paint[i] = g.categories.get(*sub).filter(|o| !o.projection.is_empty() || o.halftone).cloned();
        }
        out.railing = crate::graphics::RAILING_SUBS.map(|sub| g.hides(sub));
        out
    }

    /// Whether part `p` is hidden.
    fn hides(&self, p: crate::graphics::StairPart) -> bool {
        self.hidden.get(p as usize).copied().unwrap_or(false)
    }

    /// What was drawn from primitive `from` on, as part `p`'s override says: its colour, weight and dashes, halftone.
    fn dress(&self, d: &mut Drawing, p: crate::graphics::StairPart, from: usize) {
        let Some(Some(o)) = self.paint.get(p as usize) else { return };
        let style = &o.projection;
        let paper = d.paper();
        for i in from..d.prims.len() {
            if let Some(prim) = d.prims.get_mut(i) {
                match prim {
                    Prim::Line { color, dash, .. } => {
                        if let Some([r, g, b]) = style.color {
                            *color = Rgb(r, g, b);
                        }
                        if let Some(k) = style.dash {
                            *dash = k.pattern(paper);
                        }
                        if o.halftone {
                            *color = self.fade.apply(*color);
                        }
                    }
                    Prim::Fill { color, .. } => {
                        if let Some([r, g, b]) = style.color {
                            *color = Rgb(r, g, b);
                        }
                        if o.halftone {
                            *color = self.fade.apply(*color);
                        }
                    }
                    _ => {}
                }
            }
            if let (Some(w), Some(pen)) = (style.weight, d.pens.get_mut(i)) {
                *pen = Some(w);
            }
        }
    }
}

/// A stair in the plan of `level`, as its type says it shows there (a stair of no type as stairs always did). On its
/// own level: its risers up to the cut plane in full lines, a break mark across the run there, the rest hidden, and
/// its walk line marked UP. On the level it climbs to: all of it, the walk line marked DN. On the level below it:
/// nothing, unless its type shows it there. On a level a multistorey stair passes, both the storey that climbs from it
/// and the one that comes up to it from below.
fn stair(d: &mut Drawing, m: &Model, st: &Stair, level: impl Key, subs: &StairSubs, no_fill: bool) {
    use crate::graphics::StairPart as P;
    let level = m.guid(level);
    let storeys = stairs::storeys(m, st);
    let kind = m.types.stair.get(&st.type_name);
    let ways = subs.ways.unwrap_or_else(|| kind.map(|t| t.plan).unwrap_or_default());
    let here = storeys.iter().position(|(on, _)| *on == level);
    // The storey that ends on this level, seen from above; the one that stands on it; and the one over it, standing
    // on the level above.
    let under = match here {
        Some(i) => i.checked_sub(1).and_then(|j| storeys.get(j)),
        None if st.top_level == Some(level) => storeys.last(),
        None => None,
    };
    let over = here.and_then(|i| storeys.get(i));
    let overhead = m.level_above(level).and_then(|up| storeys.iter().find(|(on, _)| *on == up));
    if under.is_none() && over.is_none() && overhead.is_none() {
        return;
    }
    // The plane's height over the floor of its own level: where every storey's break mark is.
    let high = m.shown_range(level).cut - m.elevation(level);
    // A type's line style, else the project's style of that name in its language or in English.
    let style = |name: Option<&String>, usual: &str| {
        name.and_then(|n| m.line_styles.get(n)).or_else(|| m.line_styles.get(m.language.word(usual))).or_else(|| m.line_styles.get(usual))
    };
    let look = |way: crate::model::PlanShow| {
        let (below, above, mark) = way.look()?;
        Some(StairLook {
            below,
            above,
            mark,
            full: kind.and_then(|t| style(Some(&t.line_visible), crate::lines::MEDIUM)),
            hidden: style(kind.map(|t| &t.line_hidden), crate::lines::HIDDEN),
            fill: kind.filter(|_| !no_fill).and_then(|t| m.fill_patterns.get(&t.fill)),
            numbers: kind.is_some_and(|t| t.numbers),
            subs,
        })
    };
    let floor = |l: &stairs::Layout| l.walk.first().map_or(0.0, |w| w.1);
    if let Some(look) = overhead.and_then(|_| look(ways.below))
        && let Some((_, l)) = overhead
    {
        flights(d, m, st, l, floor(l) + high, &look);
    }
    let seen = under.and_then(|_| look(ways.above));
    if let (Some(look), Some((_, l))) = (&seen, under) {
        flights(d, m, st, l, floor(l) + high, look);
    }
    let mut up = over.and_then(|_| look(ways.same));
    // Where the storey below is drawn, what is hidden over the mark is under it: left out.
    if let (Some(look), true) = (&mut up, seen.is_some())
        && look.above == Shown::Hidden
    {
        look.above = Shown::Out;
    }
    if let (Some(look), Some((_, l))) = (&up, over) {
        flights(d, m, st, l, floor(l) + high, look);
    }
    if subs.hides(P::Path) {
        return;
    }
    let from = d.prims.len();
    let marks = kind.map_or((crate::model::ArrowHead::default(), crate::model::WalkStart::default()), |t| (t.arrow, t.walk_start));
    let rounded = kind.is_some_and(|t| t.walk_rounded);
    let walk_marked = |d: &mut Drawing, m: &Model, line: &[(P2, f64)], up: bool, marks| {
        if rounded {
            walk_marked(d, m, &round_corners(line, kind.map_or(0.0, |_| st.width / 2.0)), up, marks)
        } else {
            walk_marked(d, m, line, up, marks)
        }
    };
    match (over.filter(|_| up.is_some()), under.filter(|_| seen.is_some())) {
        (Some((_, l)), None) => walk_marked(d, m, &l.walk, true, marks),
        (None, Some((_, l))) => walk_marked(d, m, &l.walk, false, marks),
        // Up to the break mark; and down from the far end to it, along the storey below.
        (Some((_, l)), Some((_, below))) => {
            let (foot, top) = (floor(l), l.walk.last().map_or(0.0, |w| w.1));
            let share = if top > foot { (high / (top - foot)).clamp(0.0, 1.0) } else { 1.0 };
            walk_marked(d, m, &part(&l.walk, 0.0, share), true, marks);
            walk_marked(d, m, &part(&below.walk, share, 1.0), false, marks);
        }
        (None, None) => {}
    }
    subs.dress(d, P::Path, from);
}

/// `line` with each corner it turns rounded off, `r` from it at most along each side (half a side at most).
fn round_corners(line: &[(P2, f64)], r: f64) -> Vec<(P2, f64)> {
    let mut out: Vec<(P2, f64)> = line.first().copied().into_iter().collect();
    for w in line.windows(3) {
        let &[(a, _), (b, zb), (c, _)] = w else { continue };
        let (u, v) = ((b - a), (c - b));
        if u.length() < 1e-6 || v.length() < 1e-6 || u.unit().dot(v.unit()) > 0.999 {
            out.push((b, zb));
            continue;
        }
        let k = r.min(u.length() / 2.0).min(v.length() / 2.0);
        let (p, q) = (b - u.unit() * k, b + v.unit() * k);
        for i in 0..=8 {
            let t = f64::from(i) / 8.0;
            let pt = p * ((1.0 - t) * (1.0 - t)) + b * (2.0 * t * (1.0 - t)) + q * (t * t);
            out.push((pt, zb));
        }
    }
    if line.len() > 1 {
        out.extend(line.last().copied());
    }
    out
}

/// A stair's walk line with the marks its type gives it: the head at its top, the mark at its foot, and UP or DN.
fn walk_marked(d: &mut Drawing, m: &Model, line: &[(P2, f64)], up: bool, (head, foot): (crate::model::ArrowHead, crate::model::WalkStart)) {
    use crate::model::{ArrowHead, WalkStart};
    let mut pts: Vec<P2> = line.iter().map(|(p, _)| *p).collect();
    pts.dedup_by(|a, b| a.dist(*b) < 1e-6);
    if !up {
        pts.reverse();
    }
    let (Some(&first), Some(&second), [.., before, last]) = (pts.first(), pts.get(1), pts.as_slice()) else { return };
    let label = m.language.word(if up { msg!("UP") } else { msg!("DN") });
    d.line(&pts, Pen::PROJECTION, INK, false);
    let (a, b) = (d.view.px(*before), d.view.px(*last));
    let len = (b.0 - a.0).hypot(b.1 - a.1).max(1e-3);
    let (x, y) = ((b.0 - a.0) / len, (b.1 - a.1) / len);
    let (long, wide) = (d.px(10.0), d.px(4.0));
    let (l, r) = ((b.0 - x * long - y * wide, b.1 - y * long + x * wide), (b.0 - x * long + y * wide, b.1 - y * long - x * wide));
    let width = d.width(Pen::PROJECTION);
    match head {
        ArrowHead::Filled => d.push(Prim::Fill { rings: vec![vec![b, l, r]], color: INK }),
        ArrowHead::Open => d.stroke(vec![l, b, r], Pen::PROJECTION, INK, None, false),
        ArrowHead::Hollow => d.stroke(vec![b, l, r], Pen::PROJECTION, INK, None, true),
        ArrowHead::Tick => {
            let (p, q) = ((b.0 - y * wide * 1.5, b.1 + x * wide * 1.5), (b.0 + y * wide * 1.5, b.1 - x * wide * 1.5));
            d.stroke(vec![p, q], Pen::PROJECTION, INK, None, false);
        }
        ArrowHead::None => {}
    }
    let _ = width;
    let s = d.view.px(first);
    let ring = |k: f32| -> Vec<(f32, f32)> {
        (0..16)
            .map(|i| {
                let t = i as f32 / 16.0 * std::f32::consts::TAU;
                (s.0 + k * t.cos(), s.1 + k * t.sin())
            })
            .collect()
    };
    match foot {
        WalkStart::Dot => d.push(Prim::Fill { rings: vec![ring(d.px(2.5))], color: INK }),
        WalkStart::Circle => d.stroke(ring(d.px(3.5)), Pen::PROJECTION, INK, None, true),
        WalkStart::None => {}
    }
    let (a, b) = (d.view.px(first), d.view.px(second));
    let len = (b.0 - a.0).hypot(b.1 - a.1).max(1e-3);
    let (x, y) = ((b.0 - a.0) / len, (b.1 - a.1) / len);
    // Before the walk line's start, clear of it however long the word is.
    let back = font::width(label, d.px(9.0)) / 2.0 * x.abs() + d.px(5.0) * y.abs() + d.px(8.0);
    d.text(label, (a.0 - x * back, a.1 - y * back), d.px(9.0), INK);
}

/// The stretch of `line` between two shares of its length, `from` and `to`.
fn part(line: &[(P2, f64)], from: f64, to: f64) -> Vec<(P2, f64)> {
    let total: f64 = line.windows(2).map(|w| w.first().zip(w.get(1)).map_or(0.0, |(a, b)| a.0.dist(b.0))).sum();
    let (from, to) = (from * total, to * total);
    let mut out = Vec::new();
    let mut d = 0.0;
    for w in line.windows(2) {
        let &[(a, za), (b, zb)] = w else { continue };
        let len = a.dist(b);
        let at = |x: f64| {
            let f = if len > 0.0 { (x - d) / len } else { 0.0 };
            (a + (b - a) * f, za + (zb - za) * f)
        };
        if d + len >= from && d <= to {
            if out.is_empty() {
                out.push(at(from.max(d)));
            }
            out.push(at(to.min(d + len)));
        }
        d += len;
    }
    out
}

/// The runs and landings of one storey of stair `st`, as `look` draws what is under the plane at height `cut` and what
/// is over it, with a break mark across the run the plane passes through where the look has one.
fn flights(d: &mut Drawing, m: &Model, st: &Stair, l: &stairs::Layout, cut: f64, look: &StairLook) {
    use crate::graphics::StairPart as P;
    let subs = look.subs;
    let line = |d: &mut Drawing, a: P2, b: P2, over: bool, part: P| {
        if subs.hides(part) {
            return;
        }
        let (style, dash) = match if over { look.above } else { look.below } {
            Shown::Full => (look.full, None),
            Shown::Hidden => (look.hidden, Some(vec![6.0, 4.0])),
            Shown::Out => return,
        };
        let from = d.prims.len();
        let pts = vec![d.view.px(a), d.view.px(b)];
        match style {
            Some(s) => d.styled(m, s, pts, false),
            None => d.stroke(pts, BY_CATEGORY, INK, dash, false),
        }
        subs.dress(d, part, from);
    };
    // The fill of what is drawn in full lines, under the lines.
    let filled = |d: &mut Drawing, ring: Vec<P2>, over: bool, part: P| {
        if subs.hides(part) {
            return;
        }
        if let (Some(p), Shown::Full) = (look.fill, if over { look.above } else { look.below }) {
            fill_pattern(d, p, std::slice::from_ref(&ring), std::slice::from_ref(&ring), INK, (P2(0.0, 0.0), 0.0));
        }
    };
    let kind = m.types.stair.get(&st.type_name);
    let mark = kind.map_or(crate::model::CutMark::default(), |t| t.cut_mark);
    // Seen from above, a tread's front edge stands out past its riser by its nosing; and a stringer's inner edge runs
    // inside each side.
    let nosing = kind.map_or(0.0, stairs::reach);
    let stringer = kind.and_then(|t| t.side_stringers()).map_or(0.0, |(w, _)| w);
    // Where its treads run out over a side, that side's edge is theirs, and no stringer shows there.
    let sides = kind.filter(|t| stairs::treads::made(t, st)).map(|t| (t, stairs::treads::sides(t, st)));
    for run in &l.runs {
        let half = run.width / 2.0;
        // Each side's outer edge and, where a closed stringer runs, its inner one: the left's, then the right's.
        let closed = (half, (stringer > 0.0 && stringer < half).then_some(half - stringer));
        let [left, right] = sides.map_or([closed; 2], |(t, s)| {
            stairs::treads::edges(t, s, run.width)
                .map(|e| if matches!(e.stringer, Some((.., false))) { closed } else { (half + e.out, None) })
        });
        let outer = [-right.0, left.0];
        let inner = [right.1.map(|y| -y), left.1];
        let at = |along: f64, across: f64| run.start + run.u * along + run.u.perp() * across;
        let each = if run.risers > 0 { (run.z.1 - run.z.0) / f64::from(run.risers) } else { 0.0 };
        // How deep its treads are: a flight drawn along a path has its own.
        let tread = if run.risers > 1 { run.going() } else { st.tread };
        // Where the plane passes: half a tread past the last riser under it.
        let split = if each > 0.0 && cut.is_finite() {
            ((((cut - run.z.0) / each).floor() + 0.5) * tread).clamp(0.0, run.length)
        } else {
            run.length
        };
        if split > 0.0 {
            filled(d, vec![at(0.0, -half), at(split, -half), at(split, half), at(0.0, half)], false, P::Runs);
        }
        if split < run.length {
            filled(d, vec![at(split, -half), at(run.length, -half), at(run.length, half), at(split, half)], true, P::Runs);
        }
        for k in 0..run.risers {
            let k = f64::from(k);
            let edge = if k > 0.0 { (k * tread - nosing).max(0.0) } else { 0.0 };
            let (from, to) = if sides.is_some() {
                (inner[0].unwrap_or(outer[0]), inner[1].unwrap_or(outer[1]))
            } else {
                (-half + stringer, half - stringer)
            };
            line(d, at(edge, from), at(edge, to), run.z.0 + k * each > cut + 1e-6, P::Runs);
        }
        for side in inner.into_iter().flatten() {
            if split > 0.0 {
                line(d, at(0.0, side), at(split, side), false, P::Supports);
            }
            if split < run.length {
                line(d, at(split, side), at(run.length, side), true, P::Supports);
            }
        }
        for (side, inner) in outer.into_iter().zip(inner) {
            let part = if inner.is_some() || (sides.is_none() && stringer > 0.0) { P::Supports } else { P::Runs };
            if split > 0.0 {
                line(d, at(0.0, side), at(split, side), false, part);
            }
            if split < run.length {
                line(d, at(split, side), at(run.length, side), true, part);
            }
        }
        // The break mark: across the run on the slant, as the type draws it.
        if look.mark && cut >= run.z.0 && split < run.length && !subs.hides(P::CutMark) {
            let (a, b) = (at(split - 0.4 * tread, -half), at(split + 0.4 * tread, half));
            let from = d.prims.len();
            cut_mark(d, a, b, run.u * (0.22 * tread), mark);
            subs.dress(d, P::CutMark, from);
        }
    }
    // Where a run climbs onto a landing, its last riser is drawn at the nosing: the landing's edge on the riser is left out.
    let near = |q: P2, a: P2, b: P2| {
        let d = b - a;
        let f = if d.dot(d) > 0.0 { ((q - a).dot(d) / d.dot(d)).clamp(0.0, 1.0) } else { 0.0 };
        q.dist(a + d * f) < 1.0
    };
    let on_riser = |a: P2, b: P2| {
        nosing > 0.0
            && l.runs.iter().filter(|r| r.risers > 1).any(|r| {
                let n = r.u.perp() * (r.width / 2.0);
                near(a, r.end() - n, r.end() + n) && near(b, r.end() - n, r.end() + n)
            })
    };
    // A stringed stair's stringers round its landings, where its type has them: their inner edges.
    let round = kind.filter(|t| t.landing_stringers && !t.monolithic()).and_then(|t| t.side_stringers().or_else(|| t.centre_stringer()));
    for pad in &l.pads {
        let over = pad.z > cut + 1e-6;
        let part = if pad.tread { P::Runs } else { P::Landings };
        filled(d, pad.ring.clone(), over, part);
        for (a, b) in geom::ring_edges(&pad.ring) {
            if !on_riser(a, b) {
                line(d, a, b, over, part);
            }
        }
        if let (Some((w, _)), false) = (round, pad.tread) {
            for ((_, a), (_, b)) in stairs::landing_stringers(l, pad, w) {
                line(d, a, b, over, P::Supports);
            }
        }
    }
    // The contrast strips along its steps' edges: each strip's two long lines, its front one on the edge itself where it
    // stands no way back from that.
    if let Some(t) = kind {
        for s in stairs::strip::strips(m, st, t, l) {
            for (a, b) in s.lines(t.strip_setback > 0.0) {
                line(d, a, b, s.z > cut + 1e-6, P::Runs);
            }
        }
    }
    if look.numbers && !subs.hides(P::Numbers) {
        let from = d.prims.len();
        numbers(d, m, st, l, cut, look);
        subs.dress(d, P::Numbers, from);
    }
    if !look.mark {
        return;
    }
    // The plane passing through a winder, a spiral's tread or one drawn by hand: the break mark across the lowest of them
    // over it, square to the walk line there, when no run is cut.
    let in_run = l.runs.iter().any(|run| cut >= run.z.0 && cut < run.z.1);
    let lowest = l.pads.iter().filter(|p| p.tread && p.z > cut + 1e-6).min_by(|a, b| a.z.total_cmp(&b.z));
    let under = l.walk.first().is_some_and(|w| w.1 <= cut);
    if let (false, true, true, Some(pad)) = (in_run, under, cut.is_finite(), lowest) {
        let c = geom::centroid(&pad.ring);
        // The way the stair goes there: along the stretch of the walk line nearest the tread's middle.
        let way = l.walk.windows(2).filter_map(|w| Some((w.first()?.0, w.get(1)?.0))).filter(|(a, b)| a.dist(*b) > 1e-6).min_by(|x, y| {
            let far = |(a, b): &(P2, P2)| ((*a + *b) * 0.5).dist(c);
            far(x).total_cmp(&far(y))
        });
        if let Some((a, b)) = way {
            let u = (b - a).unit();
            let n = u.perp();
            // Where the line across the tread through its middle leaves it, on each side.
            let reach: Vec<f64> = geom::ring_edges(&pad.ring)
                .filter_map(|(p, q)| {
                    let (e, den) = (q - p, n.0 * (q - p).1 - n.1 * (q - p).0);
                    if den.abs() < 1e-9 {
                        return None;
                    }
                    let t = ((p - c).0 * e.1 - (p - c).1 * e.0) / den;
                    let k = ((p - c).0 * n.1 - (p - c).1 * n.0) / den;
                    (-1e-9..=1.0 + 1e-9).contains(&k).then_some(t)
                })
                .collect();
            let (lo, hi) = reach.iter().fold((0.0f64, 0.0f64), |(lo, hi), t| (lo.min(*t), hi.max(*t)));
            if hi - lo > 1.0 && !subs.hides(P::CutMark) {
                let start = d.prims.len();
                cut_mark(d, c + n * lo, c + n * hi, u * (0.2 * st.tread), mark);
                subs.dress(d, P::CutMark, start);
            }
        }
    }
}

/// A stair's break mark from `a` to `b` across it, `jog` the way the stair goes, in the type's style.
fn cut_mark(d: &mut Drawing, a: P2, b: P2, jog: P2, style: crate::model::CutMark) {
    use crate::model::CutMark;
    let mid = |f: f64| a + (b - a) * f;
    match style {
        CutMark::Zigzag => d.line(&[a, mid(0.44) + jog, mid(0.56) - jog, b], Pen::PROJECTION, INK, false),
        CutMark::Straight => d.line(&[a, b], Pen::PROJECTION, INK, false),
        CutMark::Double => {
            let k = jog * 0.35;
            d.line(&[a - k, b - k], Pen::PROJECTION, INK, false);
            d.line(&[a + k, b + k], Pen::PROJECTION, INK, false);
        }
        CutMark::Wave => {
            let mut pts = vec![a];
            for i in 0..=16 {
                let f = 0.35 + 0.3 * f64::from(i) / 16.0;
                let w = (std::f64::consts::TAU * (f - 0.35) / 0.3).sin();
                pts.push(mid(f) + jog * (0.6 * w));
            }
            pts.push(b);
            d.line(&pts, Pen::PROJECTION, INK, false);
        }
    }
}

/// Each tread of one storey of a stair numbered from its foot up, the number on the tread's middle a little to the
/// right of the walk line; where the tread is left out, so is its number.
fn numbers(d: &mut Drawing, m: &Model, st: &Stair, l: &stairs::Layout, cut: f64, look: &StairLook) {
    let foot = l.walk.first().map_or(0.0, |w| w.1);
    let each = l.runs.iter().find(|r| r.risers > 0).map_or_else(|| m.flight(st).1, |r| (r.z.1 - r.z.0) / f64::from(r.risers));
    if each <= 0.0 {
        return;
    }
    let mut treads: Vec<(P2, f64)> = Vec::new();
    for run in &l.runs {
        let step = if run.risers > 0 { (run.z.1 - run.z.0) / f64::from(run.risers) } else { 0.0 };
        let tread = if run.risers > 1 { run.going() } else { st.tread };
        for k in 1..run.risers {
            let k = f64::from(k);
            treads.push((run.start + run.u * ((k - 0.5) * tread) - run.u.perp() * (run.width / 4.0), run.z.0 + k * step));
        }
    }
    // A winder or a spiral's tread: to the right of the stretch of walk line nearest its middle.
    let aside = |c: P2| {
        let way = l.walk.windows(2).filter_map(|w| Some((w.first()?.0, w.get(1)?.0))).filter(|(a, b)| a.dist(*b) > 1e-6).min_by(|x, y| {
            let far = |(a, b): &(P2, P2)| geom::dist_to_segment(c, *a, *b);
            far(x).total_cmp(&far(y))
        });
        way.map_or(c, |(a, b)| c - (b - a).unit().perp() * (l.width / 4.0))
    };
    treads.extend(l.pads.iter().filter(|p| p.tread).map(|p| (aside(geom::centroid(&p.ring)), p.z)));
    treads.retain(|(_, z)| *z > foot + each / 2.0);
    treads.sort_by(|a, b| a.1.total_cmp(&b.1));
    let size = d.px(7.0);
    for (i, (at, z)) in treads.into_iter().enumerate() {
        let shown = if z > cut + 1e-6 { look.above } else { look.below };
        if shown == Shown::Out {
            continue;
        }
        let label = (i + 1).to_string();
        let p = d.view.px(at);
        d.text(&label, p, size, INK);
    }
}

/// A ramp in the plan of `level`, as its type says it shows there, as a stair's does (a ramp of no type as ramps always
/// were: on its own level, in full under the cut plane and dashed over it, its walk line marked UP; on the level it climbs
/// to, all of it, marked DN). Each flight the plane passes is split there, with the type's break mark across it.
fn ramp(d: &mut Drawing, m: &Model, r: &Ramp, level: impl Key, no_fill: bool) -> bool {
    let level = m.guid(level);
    let kind = m.types.ramp.get(&r.type_name);
    let own = r.level == level;
    let topped = r.top_level == Some(level) && !own;
    let under = !own && !topped && m.level_above(level) == Some(r.level);
    let ways = kind.map(|t| t.plan).unwrap_or_default();
    let way = match (own, topped, under) {
        (true, ..) => ways.same,
        (_, true, _) => ways.above,
        (.., true) => ways.below,
        _ => return false,
    };
    // A ramp of no type: under the plane in full and over it hidden, with no break mark; from above, all of it.
    let (below, above, mark) = match (kind, own) {
        (None, true) => (Shown::Full, Shown::Hidden, false),
        (None, false) if topped => (Shown::Full, Shown::Full, false),
        (None, false) => return false,
        // The type says it isn't shown there: that is drawn, as far as the View Range's own say (below) goes.
        (Some(_), _) => match way.look() {
            Some(l) => l,
            None => return true,
        },
    };
    let style = |name: Option<&String>, usual: &str| {
        name.filter(|n| !n.is_empty())
            .and_then(|n| m.line_styles.get(n))
            .or_else(|| m.line_styles.get(m.language.word(usual)))
            .or_else(|| m.line_styles.get(usual))
    };
    let full = kind.and_then(|t| style(Some(&t.line_visible), crate::lines::MEDIUM));
    let hidden = kind.and_then(|t| style(Some(&t.line_hidden), crate::lines::HIDDEN));
    let fill = kind.filter(|_| !no_fill).and_then(|t| m.fill_patterns.get(&t.fill));
    let cut_style = kind.map_or(crate::model::CutMark::default(), |t| t.cut_mark);
    let cut = m.plan_range(level).cut;
    let line = |d: &mut Drawing, pts: &[P2], over: bool| {
        if pts.len() < 2 {
            return;
        }
        let (st, dash) = match if over { above } else { below } {
            Shown::Full => (full, None),
            Shown::Hidden => (hidden, Some(vec![6.0, 4.0])),
            Shown::Out => return,
        };
        let px: Vec<(f32, f32)> = pts.iter().map(|q| d.view.px(*q)).collect();
        match st {
            Some(s) => d.styled(m, s, px, false),
            None => d.stroke(px, BY_CATEGORY, INK, dash, false),
        }
    };
    for p in crate::ramps::pieces(m, r) {
        // The plane passing through a flight: the part under it and the part over it, the mark between.
        let (parts, split) = match p.split(cut) {
            Some((a, b)) => {
                let at = (a.end_cut.first().copied(), a.end_cut.last().copied());
                (vec![a, b], Some(at))
            }
            None => (vec![p], None),
        };
        let n = parts.len();
        for (k, part) in parts.iter().enumerate() {
            let over = (part.z.0 + part.z.1) / 2.0 > cut + 1e-6;
            if let (Some(f), Shown::Full) = (fill, if over { above } else { below }) {
                fill_pattern(d, f, std::slice::from_ref(&part.ring), std::slice::from_ref(&part.ring), INK, (P2(0.0, 0.0), 0.0));
            }
            if part.landing || part.left.len() < 2 {
                for (a, b) in geom::ring_edges(&part.ring) {
                    line(d, &[a, b], over);
                }
                continue;
            }
            line(d, &part.left, over);
            line(d, &part.right, over);
            // Its ends, but not where the plane cuts it: the break mark is there.
            if k == 0 {
                line(d, &part.start_cut, over);
            }
            if k + 1 == n {
                line(d, &part.end_cut, over);
            }
        }
        if let (true, Some((Some(a), Some(b)))) = (mark, split) {
            let way = parts.first().and_then(|x| x.walk.windows(2).last().map(|w| (w[1] - w[0]).unit())).unwrap_or(P2(1.0, 0.0));
            cut_mark(d, a, b, way * 150.0, cut_style);
        }
    }
    if under {
        return true;
    }
    let l = stairs::ramp(m, r);
    match kind {
        Some(t) => {
            let walk = if t.walk_rounded { round_corners(&l.walk, r.width / 2.0) } else { l.walk.clone() };
            walk_marked(d, m, &walk, own, (t.arrow, t.walk_start));
        }
        None => walk(d, m, &l.walk, own),
    }
    true
}

/// A line from `a` to `b`, one pixel wide; dashed, `over`.
fn segment(d: &mut Drawing, a: P2, b: P2, over: bool) {
    let pts = vec![d.view.px(a), d.view.px(b)];
    d.stroke(pts, BY_CATEGORY, INK, over.then(|| vec![6.0, 4.0]), false);
}

/// A ramp of neither the plan's level nor ending on it, seen from above where all of it is under the cut plane and its top
/// over the view depth: its runs' and landings' edges, solid. Whether it was drawn.
fn ramp_below(d: &mut Drawing, m: &Model, r: &Ramp, range: &PlanRange) -> bool {
    let l = stairs::ramp(m, r);
    let heights = l.runs.iter().flat_map(|run| [run.z.0, run.z.1]).chain(l.pads.iter().map(|p| p.z));
    let (lo, hi) = heights.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), z| (lo.min(z), hi.max(z)));
    if !matches!(range.zone(lo, hi), Some(Zone::Projection | Zone::Underlay)) {
        return false;
    }
    let rings = l.runs.iter().map(|run| run.ring()).chain(l.pads.iter().map(|p| p.ring.clone()));
    for ring in rings {
        for (a, b) in geom::ring_edges(&ring) {
            segment(d, a, b, false);
        }
    }
    true
}

/// A railing in the plan of `level`, as its type shows it there (its plan display for the level it stands on, the level
/// above and the level below; a railing of no type as on its own level): what each of its parts covers in plan, its
/// rails by their two sides, those under the cut plane at height `cut` in the type's visible line style and those over it
/// in its hidden one, as the way it is shown says; `far`, a level further down the plan sees, as on the level below.
/// Whether it is one the plan shows by its type (on its level or the next).
#[allow(clippy::too_many_arguments)]
fn railing(d: &mut Drawing, m: &Model, rl: &Railing, on: Option<Guid>, level: Guid, cut: f64, off: &[bool; 4], far: bool) -> bool {
    // One all the way up a stair of several storeys: what it has in each, as one that goes up that storey alone.
    let host = rl.host.filter(|_| rl.storey.is_none()).and_then(|h| m.elements.get(h));
    if let Some(Element::Stair(st)) = host
        && st.multistorey
    {
        let storeys = m.storeys(st);
        let parts = crate::railings::parts(m, rl);
        let mut shown = false;
        for (i, (on, z, rise)) in storeys.iter().enumerate() {
            let own = || crate::railings::between(m, rl, &parts, (*z, z + rise), i + 1 == storeys.len());
            shown |= railing_storey(d, m, rl, own, *on, level, cut, off, far);
        }
        return shown;
    }
    let Some(on) = on else { return false };
    railing_storey(d, m, rl, || crate::railings::parts(m, rl), on, level, cut, off, far)
}

/// [`railing`], its `parts` those that stand on level `on`.
#[allow(clippy::too_many_arguments)]
fn railing_storey(
    d: &mut Drawing,
    m: &Model,
    rl: &Railing,
    parts: impl FnOnce() -> Vec<crate::railings::Part>,
    on: Guid,
    level: Guid,
    cut: f64,
    off: &[bool; 4],
    far: bool,
) -> bool {
    let t = m.types.railing.get(&rl.type_name);
    let ways = t.map(|t| t.plan).unwrap_or_default();
    let way = if on == level {
        ways.same
    } else if m.level_above(on) == Some(level) {
        ways.above
    } else if m.level_above(level) == Some(on) || far {
        ways.below
    } else {
        return false;
    };
    let Some((below, above, _)) = way.look() else { return true };
    let style = |name: Option<&String>, usual: &str| {
        name.and_then(|n| m.line_styles.get(n)).or_else(|| m.line_styles.get(m.language.word(usual))).or_else(|| m.line_styles.get(usual))
    };
    let (full, hidden) = (style(t.map(|t| &t.line_visible), crate::lines::MEDIUM), style(t.map(|t| &t.line_hidden), crate::lines::HIDDEN));
    let draw = |d: &mut Drawing, pts: Vec<P2>, closed: bool, over: bool| {
        let (style, dash) = match if over { above } else { below } {
            Shown::Full => (full, None),
            Shown::Hidden => (hidden, Some(vec![6.0, 4.0])),
            Shown::Out => return,
        };
        let px: Vec<(f32, f32)> = pts.into_iter().map(|q| d.view.px(q)).collect();
        match style {
            Some(s) => d.styled(m, s, px, closed),
            None => d.stroke(px, BY_CATEGORY, INK, dash, closed),
        }
    };
    let mut parts = parts();
    // What the view hides of its parts, by their subcategories.
    parts.retain(|p| !off.get(p.at.kind as usize).copied().unwrap_or(false));
    // Posts, balusters and panels first; over the cut plane none of them shows (a railing seen from above is its rails).
    for part in &parts {
        match &part.piece {
            crate::railings::Piece::Prism(ring, bottom, _) | crate::railings::Piece::Mesh { sheet: (ring, bottom, _), .. } => {
                let low = ring.iter().map(|q| bottom.at(*q)).fold(f64::MAX, f64::min);
                if low < cut {
                    draw(d, ring.clone(), true, false);
                }
            }
            crate::railings::Piece::Tube(g) if g.a[2].min(g.b[2]) < cut => draw(d, g.footprint(), true, false),
            crate::railings::Piece::Upright(u) if u.bottom() < cut && part.at.kind != crate::model::RailingPartKind::Rail => {
                draw(d, u.outline(), true, false);
            }
            _ => {}
        }
    }
    // The rails over them, each stretch filled with the paper's white, hiding what is under it, and its two sides; their brackets
    // before them, under them.
    for part in parts.iter().filter(|p| p.bracket).chain(parts.iter().filter(|p| !p.bracket)) {
        match &part.piece {
            crate::railings::Piece::Prism(..)
            | crate::railings::Piece::Tube(_)
            | crate::railings::Piece::Upright(_)
            | crate::railings::Piece::Mesh { .. } => {}
            crate::railings::Piece::Sweep { path, width, .. } => {
                // Each stretch's two sides, and its ends across.
                let half = width / 2.0;
                let flat: Vec<(P2, f64)> = path.iter().map(|q| (P2(q[0], q[1]), q[2])).collect();
                // A bend of slope alone doesn't show from above: one stretch across it, where both sides of it are cut alike.
                let mut run: Vec<(P2, f64)> = Vec::with_capacity(flat.len());
                for &q in &flat {
                    if let [.., a, b] = run.as_slice()
                        && a.0.dist(b.0) > 1e-6
                        && (b.0.dist(q.0) < 1e-6 || (b.0 - a.0).unit().dot((q.0 - b.0).unit()) > 1.0 - 1e-9)
                        && (a.1.min(b.1) >= cut) == (b.1.min(q.1) >= cut)
                        && (a.1.min(q.1) >= cut) == (a.1.min(b.1) >= cut)
                    {
                        run.pop();
                    }
                    run.push(q);
                }
                for w in run.windows(2) {
                    let (&(a, za), &(b, zb)) = (&w[0], &w[1]);
                    if a.dist(b) < 1e-6 {
                        continue;
                    }
                    let n = (b - a).unit().perp() * half;
                    let over = za.min(zb) >= cut;
                    if !(over && above == Shown::Out) && !(!over && below == Shown::Out) {
                        d.fill(&[vec![a - n, b - n, b + n, a + n]], PAPER);
                    }
                    draw(d, vec![a + n, b + n], false, over);
                    draw(d, vec![a - n, b - n], false, over);
                }
                let ends = [(flat.first(), flat.get(1)), (flat.last(), flat.len().checked_sub(2).and_then(|i| flat.get(i)))];
                for (end, next) in ends {
                    if let (Some(&(a, za)), Some(&(b, _))) = (end, next)
                        && a.dist(b) > 1e-6
                    {
                        let n = (b - a).unit().perp() * half;
                        draw(d, vec![a + n, a - n], false, za >= cut);
                    }
                }
            }
        }
    }
    // A rail's caps over its posts, over the rail they are on.
    for part in parts.iter().filter(|p| p.at.kind == crate::model::RailingPartKind::Rail) {
        let crate::railings::Piece::Upright(u) = &part.piece else { continue };
        let over = u.bottom() >= cut;
        if if over { above } else { below } != Shown::Out {
            d.fill(&[u.outline()], PAPER);
            draw(d, u.outline(), true, over);
        }
    }
    true
}

/// A stair's or a ramp's walk line, its arrow at the top, marked UP at its foot; from above, the
/// other way, marked DN.
fn walk(d: &mut Drawing, m: &Model, line: &[(P2, f64)], up: bool) {
    let mut pts: Vec<P2> = line.iter().map(|(p, _)| *p).collect();
    pts.dedup_by(|a, b| a.dist(*b) < 1e-6);
    if !up {
        pts.reverse();
    }
    let (Some(&first), Some(&second), [.., before, last]) = (pts.first(), pts.get(1), pts.as_slice()) else { return };
    let label = m.language.word(if up { msg!("UP") } else { msg!("DN") });
    d.line(&pts, Pen::PROJECTION, INK, false);
    arrow(d, d.view.px(*before), d.view.px(*last));
    let (a, b) = (d.view.px(first), d.view.px(second));
    let len = (b.0 - a.0).hypot(b.1 - a.1).max(1e-3);
    let (x, y) = ((b.0 - a.0) / len, (b.1 - a.1) / len);
    // Before the walk line's start, clear of it however long the word is.
    let back = font::width(label, d.px(9.0)) / 2.0 * x.abs() + d.px(5.0) * y.abs() + d.px(8.0);
    d.text(label, (a.0 - x * back, a.1 - y * back), d.px(9.0), INK);
}

/// The colour water is drawn in.
const WATER: Rgb = Rgb(28, 108, 196);

/// Where stormwater runs ([`crate::site::flow`]), as view setting `show` asks, in a plan at 1:`scale`: an arrow down the
/// slope at each seed, the valleys heavier, and each sink a circle with a cross and the area of the water standing there.
/// Each is drawn for the element whose top it lies on, where `seen` shows that element and the view hides no
/// subcategory of it (`hides`).
fn stormwater(
    d: &mut Drawing,
    m: &Model,
    show: &crate::site::flow::Shown,
    scale: f64,
    seen: &dyn Fn(Id) -> bool,
    hides: &dyn Fn(&str) -> bool,
) {
    let Ok(net) = crate::site::flow::Net::of(m, None) else { return };
    if net.pieces.is_empty() {
        return;
    }
    let owner = |piece: u32| net.of.get(piece as usize).copied().filter(|id| seen(*id));
    let own = |d: &mut Drawing, id: Id| {
        d.drawing(Some(id));
        d.owner = Some(id);
    };
    if show.arrows && !hides("toposolidflow") {
        let spacing = show.spacing_at(scale);
        let (long, head) = (spacing * 0.45, spacing * 0.12);
        d.sub(Some("toposolidflow"));
        for (at, way, piece) in net.arrows(spacing) {
            let Some(id) = owner(piece) else { continue };
            own(d, id);
            let (mid, side) = (P2(at[0], at[1]), way.perp());
            let (tail, tip) = (mid - way * (long / 2.0), mid + way * (long / 2.0));
            d.line(&[tail, tip], BY_CATEGORY_OWN_COLOUR, WATER, false);
            d.line(
                &[tip - way * head + side * (head / 2.0), tip, tip - way * head - side * (head / 2.0)],
                BY_CATEGORY_OWN_COLOUR,
                WATER,
                false,
            );
        }
        d.sub(None);
    }
    if show.valleys && !hides("toposolidvalley") {
        d.sub(Some("toposolidvalley"));
        for ([a, b], piece) in net.lines().0 {
            let Some(id) = owner(piece) else { continue };
            own(d, id);
            d.line(&[P2(a[0], a[1]), P2(b[0], b[1])], Pen(4), WATER, false);
        }
        d.sub(None);
    }
    if show.sinks && !hides("toposolidsink") {
        let drains = crate::site::flow::drains(m, &net, None);
        let catch = net.catchments(&drains);
        // 2.5 mm on paper.
        let r = 2.5 * scale.max(1.0);
        d.sub(Some("toposolidsink"));
        for o in catch.outfalls.iter().filter(|o| o.kind == crate::site::flow::OutfallKind::Sink) {
            let Some(id) = o.pieces.first().and_then(|p| owner(*p)) else { continue };
            own(d, id);
            let ring: Vec<P2> =
                (0..24).map(|k| f64::from(k) * std::f64::consts::TAU / 24.0).map(|a| o.at + P2(a.cos(), a.sin()) * r).collect();
            d.line(&ring, BY_CATEGORY_OWN_COLOUR, WATER, true);
            d.line(&[o.at - P2(r, 0.0), o.at + P2(r, 0.0)], BY_CATEGORY_OWN_COLOUR, WATER, false);
            d.line(&[o.at - P2(0.0, r), o.at + P2(0.0, r)], BY_CATEGORY_OWN_COLOUR, WATER, false);
            if let Some(pond) = o.pond.filter(|p| p.area > 0.0) {
                let (area, unit) = m.area(pond.area);
                let px = (2.0 * sheet::DENSITY) as f32 * d.paper();
                // Under the circle, clear of it.
                let at = d.view.px(o.at - P2(0.0, r * 2.2));
                d.text(&format!("{area:.1} {unit}"), at, px, WATER);
            }
        }
        d.sub(None);
    }
    d.owner = None;
}

/// What a plan's routed runs are drawn by: its range, what it shows, its graphics, the walls' index and its scale (1 : n).
struct Routed<'a, 'b> {
    range: &'a PlanRange,
    look: &'a Look,
    graphics: &'a crate::graphics::Graphics,
    index: Option<&'b walls::Index>,
    scale: f64,
}

/// A routed run a plan sees, as `routed_runs` draws it.
struct SeenRun {
    id: Id,
    /// Its line cut back to its fittings, in plan, and its centre line's heights at those ends.
    a: P2,
    b: P2,
    za: f64,
    zb: f64,
    /// Its centre line, where it follows the ground: its heights between those ends.
    course: Option<Vec<[f64; 3]>>,
    /// Half its width in plan, as it is drawn: none where it is one line.
    half: f64,
    double: bool,
    /// Over the cut plane: dashed.
    over: bool,
}

impl SeenRun {
    /// Its centre line's height `t` of the way from `a` to `b`.
    fn z(&self, t: f64) -> f64 {
        let at = self.a + (self.b - self.a) * t;
        let over = self.course.as_deref().and_then(|c| crate::irrigation::follow::height(c, at));
        over.unwrap_or(self.za + (self.zb - self.za) * t)
    }
}

/// The lines of each pipe, duct, cable tray, conduit and fitting of `d` in the colour of the system it is of
/// ([`Model::system_colour`]), before the view's Visibility/Graphics, filters and overrides are laid over them. Its slope and
/// its insulation keep their own.
fn system_colours(d: &mut Drawing, m: &Model) {
    let mut last: Option<(Id, Option<Rgb>)> = None;
    for (i, prim) in d.prims.iter_mut().enumerate() {
        let Some(id) = d.owners.get(i).copied().flatten() else { continue };
        let colour = match last {
            Some((was, c)) if was == id => c,
            _ => {
                let c = m.system_colour_of(id).map(|[r, g, b]| Rgb(r, g, b));
                last = Some((id, c));
                c
            }
        };
        let Some(colour) = colour else { continue };
        if d.subs.get(i).copied().flatten().is_some_and(|s| matches!(s, "pipeslope" | "pipeinsulation" | "ductinsulation")) {
            continue;
        }
        for p in prim.paint_mut() {
            if let Prim::Line { color, .. } | Prim::Fill { color, .. } = p
                && *color == INK
            {
                *color = colour;
            }
        }
    }
}

/// The lines beside run `id` in plan its insulation is seen as (none, its type has none), or round it where it stands
/// upright: in its category's Insulation subcategory.
fn insulation_lines(d: &mut Drawing, m: &Model, id: Id, e: &Element, g: &crate::runs::Geom, dashed: bool) {
    let Some(t) = m.run_insulation(e).map(|i| i.thickness) else { return };
    let (sub, colour) = (if e.category() == "duct" { "ductinsulation" } else { "pipeinsulation" }, FAINT);
    let (dg, _) = crate::routing::fitting::drawn(m, id, g);
    let shell = crate::runs::Geom { width: g.width + 2.0 * t, depth: g.depth + 2.0 * t, ..dg };
    let ring = shell.footprint();
    let dash = if dashed { d.dash(&DASHED) } else { None };
    d.sub(Some(sub));
    let mut stroke = |pts: &[P2], closed: bool| {
        let px = pts.iter().map(|p| d.view.px(*p)).collect();
        d.stroke(px, BY_CATEGORY, colour, dash.clone(), closed);
    };
    match ring.as_slice() {
        [a, b, c, e] if !g.vertical() => {
            stroke(&[*a, *b], false);
            stroke(&[*c, *e], false);
        }
        _ => stroke(&ring, true),
    }
    d.sub(None);
}

/// [`insulation_lines`] round fitting `c`, whose body is `pieces`: beside it, not across where it meets its runs.
fn fitting_insulation(d: &mut Drawing, m: &Model, c: &crate::model::Component, pieces: &[crate::family::Piece]) {
    let Some((carrier, t)) = m.fitting_insulation(c).map(|(carrier, i)| (carrier, i.thickness)) else { return };
    let ends: Vec<(P2, P2)> = m
        .component_connectors(c)
        .into_iter()
        .filter_map(|(_, at, way)| Some((at?, way?)))
        .map(|(at, way)| (P2(at[0], at[1]), P2(way[0], way[1])))
        .collect();
    d.sub(Some(if carrier == crate::routing::Carrier::Duct { "ductinsulation" } else { "pipeinsulation" }));
    for piece in pieces {
        let ring = crate::geom::grow(&piece.outline, t);
        for (a, b) in crate::geom::ring_edges(&ring) {
            let mid = (a + b) * 0.5;
            if ends.iter().all(|(at, way)| (mid - *at).dot(*way) < t * 0.5) {
                let px = [a, b].iter().map(|p| d.view.px(*p)).collect();
                d.stroke(px, BY_CATEGORY, FAINT, None, false);
            }
        }
    }
    d.sub(None);
}

/// What a plan at Fine shows inside the outline of run `e` (`g`, as it is drawn) seen from above: a cable tray's two sides as
/// they stand, and a ladder's rungs between them.
fn tray_lines(d: &mut Drawing, m: &Model, e: &Element, g: &crate::runs::Geom, dash: Option<Vec<f32>>) {
    if g.vertical() {
        return;
    }
    let (a, b) = (P2(g.a[0], g.a[1]), P2(g.b[0], g.b[1]));
    let len = a.dist(b);
    if len <= 1e-9 {
        return;
    }
    let u = (b - a) * (1.0 / len);
    let n = u.perp();
    let mut lines: Vec<[P2; 2]> = Vec::new();
    // Its rungs stand as far along it in plan as the slope leaves of them.
    let k = len / g.length().max(1e-9);
    for ((lo, hi), s0, s1) in crate::routing::shape::ladder(m, e, g) {
        lines.extend([s0, s1].map(|s| [a + u * (s * k) + n * lo.0, a + u * (s * k) + n * hi.0]));
    }
    for (lo, hi) in crate::routing::shape::sheets(m, e, crate::routing::Carrier::CableTray, g.width, g.depth) {
        // A side's inner face: the edge of it nearer the middle, where it is no floor.
        if hi.0 - lo.0 < g.width / 2.0 {
            let x = if lo.0 + hi.0 < 0.0 { hi.0 } else { lo.0 };
            lines.push([a + n * x, b + n * x]);
        }
    }
    for l in lines {
        let px = l.iter().map(|p| d.view.px(*p)).collect();
        d.stroke(px, BY_CATEGORY, INK, dash.clone(), false);
    }
}

/// A run standing upright through the cut plane of a plan at Fine: its bore, open in the poché its cut is filled with.
fn cut_hollow(d: &mut Drawing, m: &Model, e: &Element, g: &crate::runs::Geom, carrier: crate::routing::Carrier) {
    let c = P2(g.a[0], g.a[1]);
    let ring = g.footprint();
    if g.round {
        let k = crate::routing::shape::bore(m, e, g.width);
        let inner: Vec<P2> = ring.iter().map(|p| c + (*p - c) * k).collect();
        d.fill(std::slice::from_ref(&inner), PAPER);
        d.line(&inner, BY_CATEGORY, INK, true);
        return;
    }
    let sheets: Vec<Vec<P2>> = crate::routing::shape::sheets(m, e, carrier, g.width, g.depth)
        .into_iter()
        .map(|(lo, hi)| vec![c + lo, c + P2(hi.0, lo.1), c + hi, c + P2(lo.0, hi.1)])
        .collect();
    let holes = sheets.iter().fold(vec![ring], |left, s| walls::minus(&left, s));
    d.fill(&holes, PAPER);
    for h in &holes {
        d.line(h, BY_CATEGORY, INK, true);
    }
}

/// The pipes, ducts, cable trays and conduits of `mine` a plan sees (`routing::display`): each horizontal one as one line
/// along its centre or as its outline, by the plan's detail level, cut back to its fittings, dashed over the cut plane, and
/// broken (or dashed, as the view's `mep_hidden` says) where another passes over it, the project's `routing_settings` gap
/// either side of the upper one; its centre line in its Center Line subcategory where it draws both sides and the view
/// shows it; each standing one marked where it rises up through the cut or drops below the view depth. `all`, what the
/// plan looks at, are what may pass over one of `mine`. What a plan cuts and draws double is its cut outlines' already.
fn routed_runs(
    d: &mut Drawing,
    m: &Model,
    mine: &[(Id, &Element)],
    all: &[(Id, &Element)],
    at: &Routed,
    underlay: &mut std::collections::BTreeSet<Id>,
) {
    use crate::routing::display::{self, Hidden};
    let (range, detail) = (at.range, d.detail);
    let settings = m.routing_settings;
    let paper = at.scale.max(1.0);
    let hidden = at.graphics.mep_hidden.unwrap_or_default();
    let seen = |id: Id, e: &Element| -> Option<(crate::routing::Carrier, crate::runs::Geom)> {
        if !at.look.shows(id) {
            return None;
        }
        let (carrier, _) = crate::routing::preference::routed(e)?;
        let g = m.run_geom(e)?;
        let (lo, hi) = g.z_span();
        // One that follows the ground is seen as its ground is, however deep the plan looks: it lies under what is drawn.
        let buried = e.run().is_some_and(|r| r.follow.is_some());
        ((buried || range.depth - TOL < hi) && lo <= range.top).then_some((carrier, g))
    };
    // A drip line is one dotted line at every detail level, but where the cut plane passes through it.
    let drips = |e: &Element, g: &crate::runs::Geom| {
        let (lo, hi) = g.z_span();
        let cut = lo <= range.cut && range.cut < hi;
        !cut && matches!(e, Element::IrrigationPipe(_)) && m.run_type(e).is_some_and(|t| t.drip.is_some())
    };
    let horizontal = |id: Id, e: &Element, carrier: crate::routing::Carrier, g: &crate::runs::Geom| -> Option<SeenRun> {
        if g.vertical() {
            return None;
        }
        let (dg, _) = crate::routing::fitting::drawn(m, id, g);
        let double = display::double(carrier, detail) && !drips(e, g);
        Some(SeenRun {
            id,
            a: P2(dg.a[0], dg.a[1]),
            b: P2(dg.b[0], dg.b[1]),
            za: dg.a[2],
            zb: dg.b[2],
            course: e.run().and_then(|r| crate::irrigation::follow::line(m, r)),
            half: if double { g.width / 2.0 } else { 0.0 },
            double,
            over: range.cut < g.z_span().0,
        })
    };
    // What may pass over: every horizontal routed run the plan sees, by its plan box's least x.
    let mut over: Vec<(f64, f64, SeenRun)> = Vec::new();
    if hidden != Hidden::None {
        for &(id, e) in all {
            if let Some(r) = seen(id, e).and_then(|(c, g)| horizontal(id, e, c, &g)) {
                over.push((r.a.0.min(r.b.0) - r.half, r.a.0.max(r.b.0) + r.half, r));
            }
        }
        over.sort_by(|x, y| x.0.total_cmp(&y.0));
    }
    let gap = settings.gap * paper;
    let (dash, dots) = (d.dash(&DASHED), d.dash(&DRIPS));
    for &(id, e) in mine {
        let Some((carrier, g)) = seen(id, e) else { continue };
        d.drawing(Some(id));
        d.owner = Some(id);
        let (lo, hi) = g.z_span();
        if lo <= range.cut && range.under(hi) {
            underlay.insert(id);
        }
        let shell = if carrier == crate::routing::Carrier::Duct { "ductinsulation" } else { "pipeinsulation" };
        if display::double(carrier, detail) && !at.graphics.hides(shell) {
            insulation_lines(d, m, id, e, &g, range.cut < lo);
        }
        let Some(run) = horizontal(id, e, carrier, &g) else {
            if detail == Detail::Fine && lo <= range.cut && range.cut < hi {
                cut_hollow(d, m, e, &g, carrier);
            }
            standing(d, &g, carrier, display::leaves(lo, hi, range.cut, range.depth), at, &settings, paper);
            continue;
        };
        // Cut and drawn double: the cut outlines have it.
        let cut = lo <= range.cut && range.cut < hi;
        if detail == Detail::Fine && carrier == crate::routing::Carrier::CableTray {
            let drawn = crate::routing::fitting::drawn(m, id, &g).0;
            tray_lines(d, m, e, &drawn, if run.over { dash.clone() } else { None });
        }
        if cut && run.double {
            continue;
        }
        // Where others pass over it, as bands either side of each.
        let (x0, x1) = (run.a.0.min(run.b.0) - run.half, run.a.0.max(run.b.0) + run.half);
        let mut covers = Vec::new();
        for (lo_x, _, o) in over.iter() {
            if *lo_x > x1 {
                break;
            }
            if o.id == id || o.a.0.max(o.b.0) + o.half < x0 {
                continue;
            }
            let Some((t, u)) = display::crossing(run.a, run.b, o.a, o.b) else { continue };
            let (z, zo) = (run.z(t), o.z(u));
            if z + TOL < zo {
                covers.push(display::band(o.a, o.b, o.half + gap, 0.0));
            }
        }
        let shape: Vec<P2> = if run.double {
            let mut ring = crate::runs::outline_in(m, id, at.index);
            ring.extend(ring.first().copied());
            ring
        } else {
            vec![run.a, run.b]
        };
        let drip = drips(e, &g);
        d.sub(drip.then_some("dripline"));
        for (part, inside) in display::split(&shape, &covers) {
            let dashed = run.over || (inside && hidden == Hidden::Dashed);
            if inside && hidden == Hidden::Gap {
                continue;
            }
            let pts = part.iter().map(|p| d.view.px(*p)).collect();
            let pattern = if drip { dots.clone() } else { dash.clone().filter(|_| dashed) };
            d.stroke(pts, BY_CATEGORY, INK, pattern, false);
        }
        d.sub(None);
        // A conduit bent in the run draws its half of each bend: its centre line, or both its sides.
        if matches!(e, Element::Conduit(_)) {
            for b in crate::routing::carriers::bends(m, id).into_iter().flatten() {
                let arc: Vec<P2> = b.half_arc(8).iter().map(|q| P2(q[0], q[1])).collect();
                let lines: Vec<Vec<P2>> = if run.double {
                    let side = |k: f64| -> Vec<P2> {
                        (0..arc.len())
                            .map(|i| {
                                let (p, q) = (arc[i.saturating_sub(1)], arc[(i + 1).min(arc.len() - 1)]);
                                let t = q - p;
                                let n = if t.length() > 1e-9 { t.perp() * (1.0 / t.length()) } else { P2(0.0, 0.0) };
                                arc[i] + n * (k * run.half)
                            })
                            .collect()
                    };
                    vec![side(1.0), side(-1.0)]
                } else {
                    vec![arc]
                };
                for line in lines {
                    let pts = line.iter().map(|p| d.view.px(*p)).collect();
                    d.stroke(pts, BY_CATEGORY, INK, if run.over { dash.clone() } else { None }, false);
                }
            }
        }
        // Its centre line, where it draws both sides and the view shows the subcategory.
        let centre = format!("{}centerline", carrier.category());
        if let Some(sub) = crate::graphics::sub(&centre).map(|s| s.key).filter(|k| run.double && !at.graphics.hides(k)) {
            d.sub(Some(sub));
            let pts = [run.a, run.b].iter().map(|p| d.view.px(*p)).collect();
            let centre_dash = d.dash(&[14.0, 3.0, 2.0, 3.0]);
            d.stroke(pts, BY_CATEGORY, INK, centre_dash, false);
            d.sub(None);
        }
    }
    d.owner = None;
}

/// A standing routed run `g` in plan: its mark where it `leaves` the plan, in its Rise / Drop subcategory as the project's
/// `routing_settings` draw it (no smaller than their `symbol` on paper); else, or where the view hides the marks, its
/// outline where it draws both sides and a circle (a box) of the symbol's size where it draws one line.
fn standing(
    d: &mut Drawing,
    g: &crate::runs::Geom,
    carrier: crate::routing::Carrier,
    leaves: Option<crate::routing::display::Leaves>,
    at: &Routed,
    settings: &crate::routing::display::RoutingSettings,
    paper: f64,
) {
    use crate::routing::display::{Leaves, RiseDrop};
    let double = crate::routing::display::double(carrier, d.detail);
    let (lo, hi) = g.z_span();
    // Cut and drawn double, its outline is the cut outlines'; one line, or seen, it is drawn here.
    let cut = lo <= at.range.cut && at.range.cut < hi;
    let least = settings.symbol * paper;
    let c = P2(g.a[0], g.a[1]);
    // Its outline, grown about its centre to the least size where it is smaller.
    let mut ring = g.footprint();
    let size = ring.iter().map(|p| p.dist(c)).fold(0.0, f64::max) * 2.0;
    if size < least && size > 0.0 {
        let k = least / size;
        ring = ring.into_iter().map(|p| c + (p - c) * k).collect();
    } else if size <= 0.0 {
        ring = (0..24).map(|i| c + heading_of(360.0 * i as f64 / 24.0) * (least / 2.0)).collect();
    }
    let risedrop = format!("{}risedrop", carrier.category());
    let sub = crate::graphics::sub(&risedrop).map(|s| s.key);
    let marked = leaves.filter(|_| settings.rise_drop != RiseDrop::None && !sub.is_some_and(|k| at.graphics.hides(k)));
    let over = at.range.cut < lo;
    let ink = |d: &mut Drawing, pts: &[P2], closed: bool| {
        let px = pts.iter().map(|p| d.view.px(*p)).collect();
        let dash = if over { d.dash(&DASHED) } else { None };
        d.stroke(px, BY_CATEGORY, INK, dash, closed);
    };
    let Some(leaves) = marked else {
        // Unmarked: its outline where it draws both sides (but where it is cut), its circle where one line, unless the
        // project draws no marks.
        let outline = if double { !cut } else { settings.rise_drop != RiseDrop::None };
        if outline {
            ink(d, &ring, true);
        }
        return;
    };
    // The mark's circle (its box) is its own, at least the symbol's size, over a cut outline too.
    d.sub(sub);
    ink(d, &ring, true);
    if settings.rise_drop == RiseDrop::Standard {
        if g.round {
            let r = ring.iter().map(|p| p.dist(c)).fold(0.0, f64::max);
            match leaves {
                Leaves::Rise => {
                    let dot: Vec<P2> = (0..16).map(|i| c + heading_of(360.0 * i as f64 / 16.0) * (r * 0.25)).collect();
                    d.fill(&[dot], INK);
                }
                Leaves::Drop => {
                    let k = r * std::f64::consts::FRAC_1_SQRT_2;
                    ink(d, &[c + P2(-k, -k), c + P2(k, k)], false);
                    ink(d, &[c + P2(-k, k), c + P2(k, -k)], false);
                }
            }
        } else if ring.len() == 4 {
            ink(d, &[ring[0], ring[2]], false);
            if leaves == Leaves::Drop {
                ink(d, &[ring[1], ring[3]], false);
            }
        }
    }
    d.sub(None);
}

/// The unit vector at `deg` degrees from east, counter-clockwise.
fn heading_of(deg: f64) -> P2 {
    let (s, c) = deg.to_radians().sin_cos();
    P2(c, s)
}

/// Each horizontal pipe of `pipes` that falls: an arrow beside it pointing down its fall, 10 mm on paper, and its slope in
/// per cent, in the `pipeslope` subcategory (Revit's Spot Slope on a drain).
fn pipe_slopes(d: &mut Drawing, m: &Model, pipes: &[Id], scale: f64) {
    let paper = scale.max(1.0);
    let mut any = false;
    for &id in pipes {
        let Some((fall, a, b)) = crate::routing::slope::of(m, id) else { continue };
        if fall.abs() < crate::routing::slope::LEVEL || !crate::routing::slope::horizontal(m, id) {
            continue;
        }
        if !any {
            d.sub(Some("pipeslope"));
            any = true;
        }
        let (pa, pb) = (P2(a[0], a[1]), P2(b[0], b[1]));
        let len = pa.dist(pb);
        if len <= 0.0 {
            continue;
        }
        // Down the fall, beside the pipe, clear of it.
        let way = if fall > 0.0 { (pb - pa) * (1.0 / len) } else { (pa - pb) * (1.0 / len) };
        let side = way.perp();
        let width = m.elements.get(id).and_then(|e| m.run_geom(e)).map_or(0.0, |g| g.width);
        let mid = (pa + pb) * 0.5 + side * (width / 2.0 + 2.5 * paper);
        let (long, head) = ((10.0 * paper).min(len * 0.8), 1.5 * paper);
        let (tail, tip) = (mid - way * (long / 2.0), mid + way * (long / 2.0));
        d.drawing(Some(id));
        d.owner = Some(id);
        d.line(&[tail, tip], BY_CATEGORY, INK, false);
        d.line(&[tip - way * head + side * (head / 2.0), tip, tip - way * head - side * (head / 2.0)], BY_CATEGORY, INK, false);
        let label = format!("{} %", (fall.abs() * 1000.0).round() / 10.0);
        let px = (2.0 * sheet::DENSITY) as f32 * d.paper();
        let at = d.view.px(mid + side * (2.5 * paper));
        // Along the arrow, on screen (radians, y down), turned to read from below or from the right.
        let (head_px, tail_px) = (d.view.px(tip), d.view.px(tail));
        let mut angle = (head_px.1 - tail_px.1).atan2(head_px.0 - tail_px.0);
        if angle > std::f32::consts::FRAC_PI_2 - 1e-3 {
            angle -= std::f32::consts::PI;
        } else if angle < -std::f32::consts::FRAC_PI_2 - 1e-3 {
            angle += std::f32::consts::PI;
        }
        d.text_turned(&label, at, px, angle, INK);
    }
    if any {
        d.sub(None);
        d.owner = None;
    }
}

/// An arrowhead 2 mm long at pixel `b`, pointing from `a`; the way it points, on screen.
fn arrow(d: &mut Drawing, a: (f32, f32), b: (f32, f32)) -> (f32, f32) {
    arrow_long(d, a, b, crate::text::ARROWHEAD_SIZE)
}

/// [`arrow`], `size` mm on paper long.
fn arrow_long(d: &mut Drawing, a: (f32, f32), b: (f32, f32), size: f64) -> (f32, f32) {
    let len = (b.0 - a.0).hypot(b.1 - a.1).max(1e-3);
    let (x, y) = ((b.0 - a.0) / len, (b.1 - a.1) / len);
    let size = size * sheet::DENSITY;
    let (long, wide) = (d.px(size as f32), d.px((size * crate::spots::Arrowhead::FilledWide.half_width()) as f32));
    let head = vec![b, (b.0 - x * long - y * wide, b.1 - y * long + x * wide), (b.0 - x * long + y * wide, b.1 - y * long - x * wide)];
    d.push(Prim::Fill { rings: vec![head], color: INK });
    (x, y)
}

/// What ends a note's leader at pixel `to`, coming from `from`: the arrowhead its text type says, as long as it says.
fn note_head(d: &mut Drawing, t: &crate::text::TextType, from: (f32, f32), to: (f32, f32)) {
    use crate::spots::Arrowhead;
    if t.arrowhead_size <= 0.0 {
        return;
    }
    if t.leader_arrowhead == Arrowhead::FilledWide {
        arrow_long(d, from, to, t.arrowhead_size);
        return;
    }
    let (a, b) = (d.view.mm(from), d.view.mm(to));
    if a.dist(b) > 1e-9 {
        let mm = spots::paper_mm(d);
        spots::arrowhead(d, (t.leader_arrowhead, Pen::PROJECTION), b, (b - a).unit(), t.arrowhead_size * mm, INK);
    }
}

/// A roof that a plan shows from above, and its pieces ([`Model::roof_prisms_kept`]).
type RoofTop = (Id, std::sync::Arc<Vec<crate::derived::RoofPrism>>);

/// The tops of the roofs that the plan of `level` of range `range` shows from above, to hide the patterns of those under them; none where
/// it shows but one, which nothing hides.
fn roof_tops_seen(m: &Model, level: Guid, range: &PlanRange, shown: impl Fn(Id) -> bool) -> Vec<RoofTop> {
    let above = |id: Id| matches!(m.elements.get(id), Some(Element::Roof(r)) if r.level == level || roof_zone(m, id, range).0);
    let seen: Vec<Id> = m.rare("roof").into_iter().filter(|id| shown(*id) && above(*id)).collect();
    if seen.len() < 2 {
        return Vec::new();
    }
    seen.into_iter().map(|id| (id, m.roof_prisms_kept(id))).collect()
}

/// Whether a plan of range `range` sees roof `id` from above, and the heights of its eave and its ridge.
fn roof_zone(m: &Model, id: Id, range: &PlanRange) -> (bool, f64, f64) {
    let (eave, ridge) = m.roof_heights(id);
    (roof_from_above(range, (eave, ridge)), eave, ridge)
}

/// Whether a plan of `range` draws a roof reaching from `eave` to `ridge` as seen from above: it is under the cut plane.
fn roof_from_above(range: &PlanRange, (eave, ridge): (f64, f64)) -> bool {
    matches!(range.zone(eave, ridge), Some(Zone::Projection | Zone::Underlay))
}

/// A roof in the plan of its level: its outline, and where its slopes meet, its ridges, hips and
/// valleys, over the patterns its slopes show ([`roof_patterns`]).
// ponytail: openings aren't drawn; a dormer's roof covers its own. Draw them for skylights.
fn roof(
    d: &mut Drawing,
    m: &Model,
    id: Id,
    r: &Roof,
    no_fill: bool,
    (omitted, shafts_not_cutting): (Option<&std::collections::BTreeSet<Id>>, Option<&std::collections::BTreeSet<Id>>),
    tops: &[RoofTop],
) {
    let faces = m.roof_faces(r).map_or_else(|_| vec![m.roof_outline(r)], |f| f.into_iter().flat_map(|(loops, _)| loops).collect());
    // The holes the voids of what is on its faces cut it with, where they are just under its top (T16b).
    let cut_by = slab_holes(m, id, crate::hosting::FaceRole::Top, omitted);
    if !no_fill {
        roof_patterns(d, m, id, &cut_by, (omitted, shafts_not_cutting), tops);
    }
    // A shaped one's creases thin, as a shaped floor's are, its outline and courtyards as any roof's.
    let shaped = !r.shape.is_empty();
    for f in faces {
        if !no_fill {
            override_patterns(d, m, std::slice::from_ref(&f), false, (P2(0.0, 0.0), 0.0));
        }
        roof_ring(d, r, &f, if shaped { BY_CATEGORY_OWN_COLOUR } else { BY_CATEGORY }, if shaped { FAINT } else { INK });
    }
    if shaped {
        for ring in std::iter::once(&r.boundary).chain(&r.courtyards) {
            roof_ring(d, r, ring, BY_CATEGORY, INK);
        }
    }
    // A wall dormer's notch in its eave: its sides, out from under the dormer's roof.
    for (a, b) in crate::dormer_cut::notch_sides(m, m.guid(id)) {
        d.line(&[a, b], BY_CATEGORY, INK, false);
    }
    for ring in cut_by {
        d.line(&ring, BY_CATEGORY, INK, true);
    }
}

/// A ring of roof `r`, its edge broken where a dormer cut runs out through it.
fn roof_ring(d: &mut Drawing, r: &Roof, ring: &[P2], pen: Pen, ink: Rgb) {
    match crate::dormer_cut::broken_edge(r, ring) {
        Some(runs) => runs.iter().for_each(|run| d.line(run, pen, ink, false)),
        None => d.line(ring, pen, ink, true),
    }
}

/// The lines of the surface pattern of roof `id`'s material on each of its slopes, laid in the slope's own plane as an elevation lays
/// them ([`crate::fills::slope`]) and seen from above: courses closer together the steeper the slope, what runs up it as far apart as it
/// is. Not under the roofs joined to it, its dormers' among them, nor where another of `tops`, those the plan shows, stands higher, nor in
/// its openings. What the view overrides it with lies flat.
fn roof_patterns(
    d: &mut Drawing,
    m: &Model,
    id: Id,
    cut_by: &[Vec<P2>],
    (omitted, shafts_not_cutting): (Option<&std::collections::BTreeSet<Id>>, Option<&std::collections::BTreeSet<Id>>),
    tops: &[RoofTop],
) {
    use crate::fills::Target;
    let over = pattern_style(d, false);
    let Some(x) = (m.elements.get(id))
        .and_then(|e| m.materials.get(&*surfaces::material_of(m, id, e, "top", None)??))
        .filter(|x| x.surface_image.is_none())
    else {
        return;
    };
    let colour = |c: Option<[u8; 3]>| c.map_or(FAINT, |[r, g, b]| Rgb(r, g, b));
    let behind = x.surface_background.as_ref().filter(|_| over.as_ref().is_none_or(|s| s.background.is_none()));
    let front = surfaces::front(m, x).filter(|_| over.as_ref().is_none_or(|s| s.foreground.is_none()));
    let layers: Vec<(surfaces::Named, Rgb)> =
        [behind.and_then(|b| Some((surfaces::behind(m, b)?, colour(b.color)))), front.map(|p| (p, colour(x.surface_color)))]
            .into_iter()
            .flatten()
            .collect();
    if layers.is_empty() {
        return;
    }
    // The roofs run into this one lie over it where they stand.
    let covers: Vec<Vec<P2>> = (m.rare("roof").into_iter())
        .filter(|other| omitted.is_none_or(|o| !o.contains(other)))
        .filter_map(|other| match m.elements.get(other) {
            Some(Element::Roof(on)) if on.join.is_some_and(|h| m.same(h, id)) => Some(m.roof_prisms_kept(other)),
            _ => None,
        })
        .flat_map(|on| on.iter().map(|(ring, ..)| ring.clone()).collect::<Vec<_>>())
        .collect();
    // Each other roof stands over it where its top is the higher of the two.
    let higher = |ring: &[P2], top: &walls::Plane| -> Vec<Vec<P2>> {
        let near =
            |other: &[P2]| bounds(ring).zip(bounds(other)).is_some_and(|((a, b), (c, e))| a.0 < e.0 && c.0 < b.0 && a.1 < e.1 && c.1 < b.1);
        (tops.iter().filter(|(other, _)| *other != id))
            .flat_map(|(_, pieces)| pieces.iter())
            .filter(|(over, ..)| near(over))
            .map(|(over, _, at)| geom::clip(over, |q| at.at(q) - top.at(q) - 0.5))
            .filter(|over| over.len() > 2)
            .collect()
    };
    let slopes = m.roof_slopes_kept(id);
    // Each plane of its top, and its pieces in plan.
    let mut tops: Vec<(walls::Plane, Vec<Vec<P2>>)> = Vec::new();
    for (ring, bottom, top) in m.roof_prisms_kept(id).iter() {
        let Some(first) = ring.first().copied() else { continue };
        let rise = ring.iter().map(|q| top.at(*q) - bottom.at(*q)).fold(0.0, f64::max);
        let pieces = less_holes(less_holes(m.less_shafts_excluding(&bottom.lift(ring), rise, shafts_not_cutting, &[]).0, cut_by), &covers);
        let pieces = less_holes(pieces, &higher(ring, top));
        match tops.iter_mut().find(|(p, _)| crate::fills::slope::same_plane(p, top, first)) {
            Some((_, all)) => all.extend(pieces),
            None => tops.push((*top, pieces)),
        }
    }
    let [lo, hi] = d.view.shown();
    let mut strokes: Vec<([P2; 2], Rgb)> = Vec::new();
    for (top, pieces) in tops.iter().filter(|(_, pieces)| !pieces.is_empty()) {
        let (up, k) = if top.g.length() < 1e-9 { (P2(0.0, 1.0), 1.0) } else { (top.g.unit(), 1.0 / top.g.length().hypot(1.0)) };
        let across = P2(up.1, -up.0);
        // Where its pattern starts, in plan: where its slope says, else at the project's zero along it and its lowest point up it.
        let of = pieces.iter().flatten().find_map(|q| slopes.iter().find(|s| crate::fills::slope::same_plane(&s.top, top, *q)));
        let (start, angle, scale) = match of {
            Some(s) => {
                let [x, y, _] = s.starts();
                (P2(x, y), s.is.angle, s.is.scale.0)
            }
            None if k == 1.0 => (P2(0.0, 0.0), 0.0, 1.0),
            None => (up * pieces.iter().flatten().map(|q| q.dot(up)).fold(f64::INFINITY, f64::min), 0.0, 1.0),
        };
        // Points of the slope, across it and up it from there, and back.
        let on = |q: P2| P2((q - start).dot(across), (q - start).dot(up) / k);
        let seen = |q: P2| start + across * q.0 + up * (q.1 * k);
        let rings: Vec<Vec<P2>> = pieces.iter().map(|ring| ring.iter().map(|q| on(*q)).collect()).collect();
        let Some(window) = bounds(&[lo, P2(hi.0, lo.1), hi, P2(lo.0, hi.1)].map(on)) else { continue };
        for (named, color) in &layers {
            let p = named.p;
            let size = match p.target {
                Target::Drafting => sheet::DENSITY * f64::from(d.paper) / d.view.scale,
                Target::Model => scale,
            };
            // As close as they show from above: under a pixel apart they can't be read.
            let apart = p.lines.iter().map(|l| l.spacing).fold(f64::INFINITY, f64::min) * size * d.view.scale;
            if apart * k < 1.0 || apart < named.least() {
                continue;
            }
            for ring in &rings {
                match crate::fills::strokes_placed(p, std::slice::from_ref(ring), size, window, 50_000, (P2(0.0, 0.0), angle)) {
                    Some(lines) if strokes.len() + lines.len() <= 50_000 => {
                        strokes.extend(lines.into_iter().map(|l| (l.map(seen), *color)));
                    }
                    _ => {
                        too_many_lines(d);
                        return;
                    }
                }
            }
        }
    }
    let part = std::mem::replace(&mut d.part, Part::Pattern);
    for (line, color) in strokes {
        d.line(&line, Pen::FINE, color, false);
    }
    d.part = part;
}

/// Says that the pattern of the element being drawn is left out, for more lines than a drawing holds.
fn too_many_lines(d: &mut Drawing) {
    d.limited = true;
    let who = d.owner.map_or_else(|| "a fill pattern".to_string(), |id| format!("the fill pattern of element {id}"));
    let note = format!("{who} has more lines than a view can hold at this scale, so none is drawn: zoom in, or space its lines wider");
    if d.notes.len() < 32 && !d.notes.contains(&note) {
        d.notes.push(note);
    }
}

/// The short arc around `center` from `from` to `to`, as `n` segments.
fn arc(center: P2, from: P2, to: P2, n: u32) -> Vec<P2> {
    let (a, b) = (from - center, to - center);
    let start = a.1.atan2(a.0);
    let mut sweep = b.1.atan2(b.0) - start;
    if sweep > PI {
        sweep -= 2.0 * PI;
    } else if sweep < -PI {
        sweep += 2.0 * PI;
    }
    (0..=n)
        .map(|i| {
            let t = start + sweep * f64::from(i) / f64::from(n);
            center + P2(t.cos(), t.sin()) * a.length()
        })
        .collect()
}

/// A number as a dimension shows it: to the hundredth, without trailing zeros.
fn figure(x: f64) -> String {
    format!("{}", (x * 100.0).round() / 100.0 + 0.0)
}

/// Fill pattern `p` over `rings` (model mm; `pieces`, the same with their holes cut out, for a solid one) in `color`, its
/// lines thin, started at `placed`'s origin and turned its angle. Lines closer than a pixel are too dense to read: left out,
/// and so are all of them when there would be more than a drawing can hold, which `d.notes` says.
fn fill_pattern(
    d: &mut Drawing,
    p: &crate::fills::FillPattern,
    rings: &[Vec<P2>],
    pieces: &[Vec<P2>],
    color: Rgb,
    placed: impl Into<Placed>,
) {
    let placed = placed.into();
    let part = std::mem::replace(&mut d.part, Part::Pattern);
    if p.is_solid() {
        d.fill(pieces, color);
        d.part = part;
        return;
    }
    let [lo, hi] = d.view.shown();
    let window = (lo, hi);
    // A drafting pattern's mm are the view's paper's.
    let k = match p.target {
        crate::fills::Target::Drafting => (sheet::DENSITY as f32 * d.paper) as f64 / d.view.scale,
        crate::fills::Target::Model => placed.scale,
    };
    let closest = p.lines.iter().map(|l| l.spacing).fold(f64::INFINITY, f64::min) * k * d.view.scale;
    if closest >= 1.0 {
        match crate::fills::strokes_placed(p, rings, k, window, 50_000, (placed.at, placed.angle)) {
            Some(strokes) => {
                for [a, b] in strokes {
                    d.line(&[a, b], Pen::FINE, color, false);
                }
            }
            None => too_many_lines(d),
        }
    }
    d.part = part;
}

fn pattern_style(d: &Drawing, cut: bool) -> Option<crate::graphics::Style> {
    let s = d.pattern_styles.get(&d.owner?)?.get(usize::from(cut))?;
    (s.foreground.is_some() || s.background.is_some()).then(|| s.clone())
}

/// The overridden layers, clipped to the same pieces as the original surface. Whether its foreground replaces the material's.
fn override_patterns(d: &mut Drawing, m: &Model, pieces: &[Vec<P2>], cut: bool, placed: impl Into<Placed>) -> bool {
    let placed = placed.into();
    let Some(s) = pattern_style(d, cut) else { return false };
    let from = d.prims.len();
    for layer in [&s.background, &s.foreground].into_iter().flatten() {
        let Some(p) = layer.pattern.as_ref().and_then(|n| m.fill_patterns.get(n)) else { continue };
        let [r, g, b] = layer.color;
        fill_pattern(d, p, pieces, pieces, Rgb(r, g, b), placed);
    }
    // Transparency is a surface's: what the view cuts stays opaque.
    if !cut {
        see_through(d, from);
    }
    s.foreground.is_some()
}

/// How a region is filled, whoever's it is (a drafting filled region, a family's Filled or Masking Region in a plan or on a
/// sheet): its layers (pattern and colour, background first), whether it masks what lies under it, where its patterns start
/// and how far they're turned (degrees), the part a solid layer is drawn in, and whether the model's ink is kept above it.
pub(crate) struct RegionFill<'a> {
    pub layers: Vec<(&'a crate::fills::FillPattern, Rgb)>,
    pub masking: bool,
    pub placed: (P2, f64),
    pub part: Part,
    pub foreground: bool,
}

/// Filled region type `t`'s layers, background first, each in its colour unless `colour` gives another; a view's override of
/// the element's patterns (`over`) replaces a layer's pattern and colour.
fn region_layers<'a>(
    m: &'a Model,
    t: &crate::fills::FilledRegionType,
    colour: Option<[u8; 3]>,
    over: Option<&crate::graphics::Style>,
) -> Vec<(&'a crate::fills::FillPattern, Rgb)> {
    [
        (&t.background, t.background_color, over.and_then(|s| s.background.as_ref())),
        (&t.foreground, t.foreground_color, over.and_then(|s| s.foreground.as_ref())),
    ]
    .into_iter()
    .filter_map(|(name, color, layer)| {
        let (name, rgb) = layer.map_or((name, colour.unwrap_or(color)), |p| (&p.pattern, p.color));
        Some((name.as_ref().and_then(|n| m.fill_patterns.get(n))?, Rgb(rgb[0], rgb[1], rgb[2])))
    })
    .collect()
}

/// Regions filled as `fill` says: over the paper where it masks, then each layer (a solid one filled, a drafting one's lengths
/// mm on the view's paper, a model one's mm), then the model's ink kept above where it asks. What every filled region draws
/// with: a drafting filled region's and a family's alike.
pub(crate) fn paint_regions(d: &mut Drawing, m: &Model, regions: &[crate::geom::Region], fill: &RegionFill) {
    let part = std::mem::replace(&mut d.part, fill.part);
    for region in regions {
        let rings: Vec<Vec<P2>> = std::iter::once(region.outer.clone()).chain(region.holes.iter().cloned()).collect();
        // Its outline less its holes, as triangles corner to corner (`triangulation::pieces`, as a floor's): a solid fill and
        // a mask need them, and they cost more than a pattern's lines do, which run through the rings as they are.
        let pieces = if fill.masking || fill.layers.iter().any(|(p, _)| p.is_solid()) {
            crate::triangulation::pieces(&region.outer, &region.holes)
        } else {
            Vec::new()
        };
        if fill.masking {
            d.fill(&pieces, PAPER);
            regions::mask(d, &pieces);
        }
        let before_patterns = d.prims.len();
        for &(p, color) in &fill.layers {
            if p.is_solid() {
                d.fill(&pieces, color);
            } else {
                fill_pattern(d, p, &rings, &pieces, color, fill.placed);
            }
        }
        if fill.foreground && !fill.masking && d.prims.len() > before_patterns {
            regions::foreground(d, m, &rings);
        }
    }
    d.part = part;
}

/// A filled region's boundary: each line (in the drawing's axes through `at`) in its own style, else in `style`; an
/// invisible one, or one with no style of its own where `style` is none (Invisible lines), not at all. `colour` gives every
/// line a colour of its own.
fn region_boundary(
    d: &mut Drawing,
    m: &Model,
    lines: &[crate::sketch::SketchLine],
    style: Option<&str>,
    colour: Option<[u8; 3]>,
    at: impl Fn(P2) -> P2,
) {
    for l in lines.iter().filter(|l| !l.invisible) {
        let Some(st) = l.style.as_deref().or(style).and_then(|n| m.line_styles.get(n)) else { continue };
        let pts = l.points().into_iter().map(|p| d.view.px(at(p))).collect();
        match colour {
            Some(c) => d.styled(m, &crate::lines::LineStyle { color: c, ..st.clone() }, pts, false),
            None => d.styled(m, st, pts, false),
        }
    }
}

/// A filled region: over the paper where its type masks, its background pattern, then its foreground, each in its colour
/// (a solid one filled, a drafting one's lengths mm on the view's paper, a model one's mm), then its boundary's lines in
/// their style, unless it has none. A sketch that doesn't close draws nothing.
pub(crate) fn filled_region(d: &mut Drawing, m: &Model, r: &FilledRegion) {
    let Some(t) = m.region_types.get(&r.type_name) else { return };
    let Ok(profile) = crate::sketch::solve(&r.sketch) else { return };
    // A view's override of the type's foreground or background replaces that layer's pattern and colour.
    let over = pattern_style(d, false);
    let layers = region_layers(m, t, None, over.as_ref());
    let fill =
        RegionFill { layers, masking: t.masking, placed: (r.pattern_origin, r.pattern_angle), part: Part::Pattern, foreground: true };
    paint_regions(d, m, &profile.regions, &fill);
    region_boundary(d, m, &r.sketch, r.line_style.as_deref(), None, |p| p);
}

/// The tags of cloud `id` those `shown` takes, in a view that isn't a plan: a section, an elevation or a sheet.
pub(crate) fn cloud_tags(d: &mut Drawing, m: &Model, id: Id, shown: impl Fn(Id) -> bool) {
    if m.cloud(id).is_none() {
        return;
    }
    let owner = d.owner;
    for (tid, t) in m.cloud_tags(id).into_iter().filter(|(tid, _)| shown(*tid)) {
        d.owner = Some(tid);
        tag(d, m, t, &crate::rooms::Rooms::new(m), false);
    }
    d.owner = owner;
}

/// A detail line, in its style's pen, colour and pattern: its dashes as long on the paper the view stands for as the
/// pattern says, solid where they'd be too small to see.
pub(crate) fn detail_line(d: &mut Drawing, m: &Model, l: &DetailLine) {
    let Some(st) = m.line_styles.get(&l.style).filter(|_| m.cloud_shown(l)) else { return };
    // A closed one is stroked as a ring, so its dashes and its corner run on round its first point.
    let closed = l.curve.is_closed() && l.insulation.is_none();
    let mut pts: Vec<(f32, f32)> = l.drawn(m).into_iter().map(|p| d.view.px(p)).collect();
    if closed && pts.len() > 2 {
        pts.pop();
    }
    let [r, g, b] = st.color;
    d.styled(m, st, pts, closed);
    // Its centre marks: a cross 3 mm across on paper, solid.
    if l.centre_mark {
        let arm = d.px((1.5 * sheet::DENSITY) as f32);
        for c in l.curve.centres() {
            let (x, y) = d.view.px(c);
            d.stroke(vec![(x - arm, y), (x + arm, y)], st.pen, Rgb(r, g, b), None, false);
            d.stroke(vec![(x, y - arm), (x, y + arm)], st.pen, Rgb(r, g, b), None, false);
        }
    }
}

/// The edge element `id` draws in plan `key` nearest `at`, within `reach` mm: a straight piece of one of its lines, its
/// ends in plan mm. What Linework picks.
pub fn edge_at(m: &Model, key: Id, id: Id, at: P2, reach: f64) -> Option<(P2, P2)> {
    line_at(m, key, id, at, reach, false)
}

/// Every edge element `id` draws in plan `key` within `reach` mm of `at` (as [`edge_at`] finds one) and a little past it,
/// nearest first: an edge at the rim of the reach is still seen. What says which Linework is on an edge that is drawn.
pub fn edges_at(m: &Model, key: Id, id: Id, at: P2, reach: f64) -> Vec<(P2, P2)> {
    lines_at(m, key, id, at, reach, false).into_iter().map(|(_, a, b)| (a, b)).collect()
}

impl Drawing {
    /// The straight pattern line nearest `at`, within `tol` px, of those this drawing shows: whose pattern it is, and the line's
    /// ends in the view's mm. What Align moves a wall's pattern by in a section or an elevation.
    pub fn pattern_line(&self, at: (f32, f32), tol: f32) -> Option<(Id, (P2, P2))> {
        let q = P2(f64::from(at.0), f64::from(at.1));
        let mut best: Option<(f64, Id, (P2, P2))> = None;
        for ((prim, part), owner) in self.prims.iter().zip(&self.parts).zip(&self.owners) {
            let (Prim::Line { pts, .. }, true, Some(id)) = (prim, part.laid(), owner) else { continue };
            for w in pts.windows(2) {
                let [a, b] = [w[0], w[1]].map(|p| P2(f64::from(p.0), f64::from(p.1)));
                let d = geom::dist_to_segment(q, a, b);
                // A piece shorter than this is a dot.
                if a.dist(b) >= 4.0 && d <= f64::from(tol) && best.as_ref().is_none_or(|(e, ..)| d < *e) {
                    best = Some((d, *id, (self.view.mm(w[0]), self.view.mm(w[1]))));
                }
            }
        }
        best.map(|(_, id, line)| (id, line))
    }
}

/// The line of element `id`'s fill pattern in plan `key` nearest `at`, within `reach` mm, its ends in plan mm: what Align
/// moves a region's or a floor's model pattern by; of a ceiling, a line of its tiles too, in its ceiling plan.
pub fn pattern_line_at(m: &Model, key: Id, id: Id, at: P2, reach: f64) -> Option<(P2, P2)> {
    line_at(m, key, id, at, reach, true)
}

fn line_at(m: &Model, key: Id, id: Id, at: P2, reach: f64, pattern: bool) -> Option<(P2, P2)> {
    lines_at(m, key, id, at, reach, pattern).into_iter().find(|(dist, ..)| *dist <= 10.0).map(|(_, a, b)| (a, b))
}

/// The straight pieces of element `id`'s lines in plan `key` (its fill pattern's, when `pattern`) within `reach` mm of `at`
/// and half a pixel more, nearest first, each with its distance in pixels, 10 of which are `reach`.
fn lines_at(m: &Model, key: Id, id: Id, at: P2, reach: f64, pattern: bool) -> Vec<(f64, P2, P2)> {
    // A window round the point, 10 px to `reach`, drawn without the view's own linework (an edge drawn unseen is still one).
    let scale = 10.0 / reach.max(1.0);
    let view = View { angle: 0.0, scale, cx: at.0, cy: at.1, width: 1000, height: 1000 };
    if !pattern {
        let centerlines: Option<Vec<Vec<P2>>> =
            match m.elements.get(id).filter(|e| m.annotation_in(e, key, false) || m.annotation_in(e, key, true)) {
                Some(Element::DetailLine(l)) => Some(vec![l.curve.points()]),
                Some(Element::FilledRegion(r)) => Some(r.sketch.iter().map(|l| l.points()).collect()),
                _ => None,
            };
        if let Some(lines) = centerlines {
            let mut out: Vec<_> = lines
                .iter()
                .flat_map(|pts| pts.windows(2))
                .map(|w| (geom::dist_to_segment(at, w[0], w[1]) * scale, w[0], w[1]))
                .filter(|(d, ..)| *d <= 10.5)
                .collect();
            out.sort_by(|a, b| a.0.total_cmp(&b.0));
            return out;
        }
    }
    let bare;
    let m = match crate::graphics::graphics_of(m, key).filter(|g| !g.linework.is_empty()) {
        Some(_) => {
            let mut c = m.clone();
            if let Some(g) = c.elements.get_mut(c.plan_source(key)).and_then(crate::graphics::graphics_mut) {
                g.linework.clear();
            }
            bare = c;
            &bare
        }
        None => m,
    };
    // A ceiling is drawn in the ceiling plan alone.
    let up = pattern && matches!(m.elements.get(id), Some(Element::Ceiling(_)));
    let d = if up { draw_ceiling(m, key, view) } else { draw(m, key, view) };
    // What a view overrides a roof's pattern with lies flat in its plan, not on its slopes, so there's nothing there to lay.
    let flat = |[seen, _]: &[crate::graphics::Style; 2]| seen.foreground.is_some() || seen.background.is_some();
    if pattern && matches!(m.elements.get(id), Some(Element::Roof(_))) && d.pattern_styles.get(&id).is_some_and(flat) {
        return Vec::new();
    }
    let q = view.px(at);
    let near = |a: (f32, f32), b: (f32, f32)| geom::dist_to_segment(P2(f64::from(q.0), f64::from(q.1)), pt(a), pt(b));
    let mut out: Vec<_> = (d.prims.iter().zip(&d.owners).zip(&d.parts))
        .filter(|((_, o), part)| {
            **o == Some(id) && if pattern { part.laid() } else { !matches!(part, Part::Text | Part::Pattern | Part::Revision) }
        })
        .flat_map(|((p, _), _)| match p {
            Prim::Line { pts, closed, .. } => segments(pts, *closed),
            _ => Vec::new(),
        })
        .map(|(a, b)| (near(a, b), view.mm(a), view.mm(b)))
        .filter(|(dist, ..)| *dist <= 10.5)
        .collect();
    out.sort_by(|x, y| x.0.total_cmp(&y.0));
    out
}

fn pt((x, y): (f32, f32)) -> P2 {
    P2(f64::from(x), f64::from(y))
}

/// A line's straight pieces, round to its first point again where it's closed.
fn segments(pts: &[(f32, f32)], closed: bool) -> Vec<((f32, f32), (f32, f32))> {
    let mut out: Vec<_> = pts.windows(2).map(|w| (w[0], w[1])).collect();
    if closed && pts.len() > 2 {
        out.extend(pts.last().copied().zip(pts.first().copied()));
    }
    out
}

/// The view's Linework: each edge it lists drawn in its line style, or not at all, where its element draws a line along it
/// (within a pixel of it, as far as the two overlap); the rest of the element's lines as they were. One pass over the
/// drawing: an element's lines are split along its edges one after another, in the order the view lists them.
fn linework(d: &mut Drawing, m: &Model, items: &[crate::graphics::Linework]) {
    let px_per_mm = sheet::DENSITY as f32 * d.paper;
    let mut edges: std::collections::HashMap<Id, Vec<Edge>> = std::collections::HashMap::new();
    for l in items {
        let Some(id) = m.elements.id(l.element) else { continue };
        let style = l.style.as_ref().and_then(|n| m.line_styles.get(n)).map(|st| {
            let dash = st.pattern.as_ref().and_then(|p| m.line_patterns.get(p)).and_then(|p| p.dash(px_per_mm));
            EdgeStyle {
                pen: st.pen,
                color: Rgb(st.color[0], st.color[1], st.color[2]),
                dash,
                cap: st.cap,
                pattern: st.pattern.as_ref().and_then(|n| m.line_patterns.get(n)).filter(|p| !p.is_dash()).cloned(),
            }
        });
        if l.style.is_some() && style.is_none() {
            continue;
        }
        let (a, b) = (pt(d.view.px(l.from)), pt(d.view.px(l.to)));
        let len = a.dist(b);
        if len < 1e-3 {
            continue;
        }
        edges.entry(id).or_default().push(Edge { a, u: (b - a) * (1.0 / len), len, style, k: px_per_mm });
    }
    if edges.is_empty() {
        return;
    }
    let subs = d.take_subs();
    let caps = d.take_caps();
    let prims = std::mem::take(&mut d.prims);
    let (owners, parts, pens) = (std::mem::take(&mut d.owners), std::mem::take(&mut d.parts), std::mem::take(&mut d.pens));
    for (((((prim, owner), part), pen), sub), cap) in prims.into_iter().zip(owners).zip(parts).zip(pens).zip(subs).zip(caps) {
        d.sub = sub;
        let mine = owner.and_then(|id| edges.get(&id)).filter(|_| !matches!(part, Part::Text | Part::Pattern));
        let (Some(mine), Prim::Line { .. }) = (mine, &prim) else {
            keep(d, prim, owner, part, pen, cap);
            continue;
        };
        let mut pieces = vec![(prim, pen, cap)];
        for edge in mine {
            pieces = pieces.into_iter().flat_map(|(prim, pen, cap)| along(prim, pen, cap, edge)).collect();
        }
        for (prim, pen, cap) in pieces {
            let pattern = mine
                .iter()
                .rev()
                .find(|edge| {
                    let Prim::Line { pts, .. } = &prim else { return false };
                    pts.iter().all(|&p| {
                        let p = pt(p) - edge.a;
                        p.cross(edge.u).abs() <= 1.0 && p.dot(edge.u) >= -0.01 && p.dot(edge.u) <= edge.len + 0.01
                    })
                })
                .and_then(|edge| {
                    let style = edge.style.as_ref()?;
                    Some((style.pattern.as_ref()?, style.color, edge.k))
                });
            if let (Some((pattern, color, k)), Prim::Line { pts, .. }, Some(pen)) = (pattern, &prim, pen) {
                for graphic in pattern.geometry(pts, k, d.width(pen), color) {
                    keep(d, graphic.prim, owner, Part::LinePattern, graphic.weighted.then_some(pen), cap);
                }
            } else {
                keep(d, prim, owner, part, pen, cap);
            }
        }
    }
    d.sub = None;
}

/// An edge of Linework in pixels: its start `a`, the way it runs `u` for `len`, and the style it takes (none, unseen).
struct Edge {
    a: P2,
    u: P2,
    len: f64,
    style: Option<EdgeStyle>,
    k: f32,
}

struct EdgeStyle {
    pen: Pen,
    color: Rgb,
    dash: Option<Vec<f32>>,
    cap: crate::lines::LineCap,
    pattern: Option<crate::lines::LinePattern>,
}

/// The line `prim`, split where `edge` begins and ends along it: the pieces on the edge in its style (gone, when it is
/// unseen), the rest as they were. A line off the edge comes back whole.
fn along(prim: Prim, pen: Option<Pen>, cap: crate::lines::LineCap, edge: &Edge) -> Vec<(Prim, Option<Pen>, crate::lines::LineCap)> {
    let Prim::Line { pts, width, color, dash, closed } = &prim else { return vec![(prim, pen, cap)] };
    let Edge { a, u, len, style, .. } = edge;
    // Each piece of the line, marked when it lies on the edge.
    let mut runs: Vec<(bool, Vec<(f32, f32)>)> = Vec::new();
    let mut put = |on: bool, p: P2, q: P2| {
        let (p, q) = ((p.0 as f32, p.1 as f32), (q.0 as f32, q.1 as f32));
        match runs.last_mut() {
            Some((was, run)) if *was == on && run.last() == Some(&p) => run.push(q),
            _ => runs.push((on, vec![p, q])),
        }
    };
    for (p, q) in segments(pts, *closed) {
        let (p, q) = (pt(p), pt(q));
        let across = |r: P2| (r - *a).cross(*u).abs();
        let (sp, sq) = ((p - *a).dot(*u), (q - *a).dot(*u));
        let (lo, hi) = (sp.min(sq).max(0.0), sp.max(sq).min(*len));
        if across(p) > 1.0 || across(q) > 1.0 || hi - lo < 0.5 {
            put(false, p, q);
            continue;
        }
        // Along from p: before the edge, on it, after it.
        let at = |s: f64| p + (q - p) * ((s - sp) / (sq - sp));
        let (s0, s1) = if sp <= sq { (lo, hi) } else { (hi, lo) };
        let (x0, x1) = (at(s0), at(s1));
        if p.dist(x0) > 0.01 {
            put(false, p, x0);
        }
        put(true, x0, x1);
        if x1.dist(q) > 0.01 {
            put(false, x1, q);
        }
    }
    if !runs.iter().any(|(on, _)| *on) {
        return vec![(prim, pen, cap)];
    }
    runs.into_iter()
        .filter_map(|(on, run)| match (on, style) {
            (false, _) => Some((Prim::Line { pts: run, width: *width, color: *color, dash: dash.clone(), closed: false }, pen, cap)),
            (true, Some(EdgeStyle { pen: p, color: c, dash: k, cap: st_cap, .. })) => {
                Some((Prim::Line { pts: run, width: *width, color: *c, dash: k.clone(), closed: false }, Some(*p), *st_cap))
            }
            (true, None) => None,
        })
        .collect()
}

/// `prim` back in the drawing, with its owner, part, pen and end cap.
fn keep(d: &mut Drawing, prim: Prim, owner: Option<Id>, part: Part, pen: Option<Pen>, cap: crate::lines::LineCap) {
    d.subs.resize(d.prims.len(), None);
    d.subs.push(d.sub);
    if cap != crate::lines::LineCap::Round || !d.caps.is_empty() {
        d.caps.resize(d.prims.len(), crate::lines::LineCap::Round);
        d.caps.push(cap);
    }
    d.prims.push(prim);
    d.owners.push(owner);
    d.parts.push(part);
    d.pens.push(pen);
}

/// What a repeating detail draws of a Generic Annotation is marked as: the repeat owns it and draws in the model's line weights,
/// and the symbol keeps to the annotation's, as one placed by itself does ([`annotates`], [`Drawing::weigh`]).
const SYMBOL: &str = "annotation";

/// A repeating detail's members where it puts them: its regions under its lines, notes and symbols. `sheet` when it is on a
/// sheet, where a symbol's millimetres are the paper's ([`annotation_symbol`]).
pub(crate) fn detail_members(d: &mut Drawing, m: &Model, members: &[Element], sheet: bool) {
    for e in members {
        if let Element::FilledRegion(r) = e {
            filled_region(d, m, r);
        }
    }
    for e in members {
        match e {
            Element::DetailLine(l) => detail_line(d, m, l),
            Element::Text(n) => note(d, m, n),
            Element::Table(t) => table::draw(d, m, t),
            Element::Annotation(a) => {
                let mark = m.families.get(&a.family).is_some_and(|f| f.paper_scale()).then_some(SYMBOL);
                let was = std::mem::replace(&mut d.sub, mark);
                annotation_symbol(d, m, a, sheet);
                d.sub = was;
            }
            _ => {}
        }
    }
}

/// A text note's type, laid out: what its drawing and a front end's editor read.
pub fn note_layout(m: &Model, n: &Note) -> crate::text::Layout {
    if n.linked() {
        return crate::text::Layout::clone(&crate::text::flow::layout(m, n));
    }
    let t = m.text_types.get(&n.type_name).cloned().unwrap_or_default();
    crate::text::layout_block(&t, &n.text, &crate::text::styles(&t, &n.text, n.override_format, &n.runs), &n.block())
}

/// Where a note's layout lands in a drawing: the pixel of its top left, the pixels a mm of paper is, and how far it is
/// turned, radians clockwise on screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoteFrame {
    pub at: (f32, f32),
    pub k: f32,
    pub angle: f32,
}

impl NoteFrame {
    /// Point `(x, y)` of the layout (mm, y down) as a pixel of the drawing.
    pub fn px(&self, (x, y): (f64, f64)) -> (f32, f32) {
        let (sin, cos) = self.angle.sin_cos();
        let (x, y) = (x as f32 * self.k, y as f32 * self.k);
        (self.at.0 + x * cos - y * sin, self.at.1 + x * sin + y * cos)
    }

    /// Pixel `p` of the drawing as a point of the layout.
    pub fn mm(&self, p: (f32, f32)) -> (f64, f64) {
        let (sin, cos) = self.angle.sin_cos();
        let (dx, dy) = (p.0 - self.at.0, p.1 - self.at.1);
        let k = self.k.max(f32::EPSILON);
        (f64::from((dx * cos + dy * sin) / k), f64::from((-dx * sin + dy * cos) / k))
    }

    /// Attachment, elbow and target in drawing pixels, shared by the stroke and its edit grips. The elbow is on the line drawn:
    /// a leader given none has it in the middle of a straight line or an arc, where a drag bends it, or at its shoulder's corner.
    pub fn leader(
        &self,
        view: View,
        width: f64,
        t: &crate::text::TextType,
        kind: LeaderKind,
        leader: crate::text::leaders::Leader,
    ) -> [(f32, f32); 3] {
        let to = view.px(leader.end());
        let corner = leader.elbow().map(|p| view.px(p));
        let off = if t.border { t.border_offset } else { 0.4 * t.size };
        let right = self.mm(corner.unwrap_or(to)).0 > width / 2.0;
        let (fx, fy) = (if right { width + off } else { -off }, t.size / 2.0);
        let from = self.px((fx, fy));
        // An automatic shoulder goes away from the note, at most one letter high and never past the target.
        let elbow = corner.unwrap_or_else(|| {
            if kind == LeaderKind::Straight {
                return ((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0);
            }
            let side = if right { 1.0 } else { -1.0 };
            let along = (self.mm(to).0 - fx) * side;
            let reach = side * if along > 0.0 { t.size.min(along) } else { t.size };
            let (x, y) = self.px((fx + reach, fy));
            match kind {
                // The middle of the arc that bows from the shoulder's corner.
                LeaderKind::Curved => ((from.0 + 2.0 * x + to.0) / 4.0, (from.1 + 2.0 * y + to.1) / 4.0),
                _ => (x, y),
            }
        });
        [from, elbow, to]
    }
}

impl Drawing {
    /// Where note `n` lands in this drawing.
    pub fn note_frame(&self, n: &Note) -> NoteFrame {
        // Counter-clockwise in the view, clockwise on screen.
        NoteFrame { at: self.view.px(n.at), k: self.px(sheet::DENSITY as f32), angle: -(n.angle.to_radians() as f32) }
    }
}

/// The note `e` is when its text type has an opaque background: a view draws it after the rest of its annotation, so it hides
/// what it crosses, whichever was placed first.
pub(crate) fn opaque_note<'a>(m: &Model, e: &'a Element) -> Option<&'a Note> {
    match e {
        Element::Text(n) if m.text_types.get(&n.type_name).is_some_and(|t| t.background == crate::dims::Background::Opaque) => Some(n),
        _ => None,
    }
}

/// A text note: its lines down from its top left corner in its type's lettering, turned as it is, its border when its
/// type has one, and each of its leaders with its type's arrowhead at the end.
pub(crate) fn note(d: &mut Drawing, m: &Model, n: &Note) {
    let t = m.text_types.get(&n.type_name).cloned().unwrap_or_default();
    let layout = note_layout(m, n);
    let frame = d.note_frame(n);
    let color = Rgb(t.color[0], t.color[1], t.color[2]);
    text_background(d, &t, &layout, frame);
    lettering(d, &layout, frame, color);
    if t.border {
        let [l, top, r, b] = layout.frame(t.border_offset);
        let ring = [(l, top), (r, top), (r, b), (l, b)].into_iter().map(|p| frame.px(p)).collect();
        d.stroke(ring, t.border_pen, color, None, true);
    }
    for leader in n.leaders() {
        let [from, elbow, to] = frame.leader(d.view, layout.width, &t, n.leader_kind, leader);
        match n.leader_kind {
            LeaderKind::Straight if leader.elbow().is_none() => {
                d.stroke(vec![from, to], Pen::PROJECTION, INK, None, false);
                note_head(d, &t, from, to);
            }
            LeaderKind::Straight | LeaderKind::TwoSegment => {
                d.stroke(vec![from, elbow, to], Pen::PROJECTION, INK, None, false);
                note_head(d, &t, elbow, to);
            }
            LeaderKind::Curved => {
                // A quadratic curve from the note's side to the point, its middle at the elbow. With none given it leaves the
                // note level, bowing from the corner a two-segment leader bends at.
                let bow = (2.0 * elbow.0 - (from.0 + to.0) / 2.0, 2.0 * elbow.1 - (from.1 + to.1) / 2.0);
                let mut arc = Vec::with_capacity(17);
                for step in 0..=16 {
                    let u = step as f32 / 16.0;
                    let (a, b, c) = ((1.0 - u) * (1.0 - u), 2.0 * u * (1.0 - u), u * u);
                    arc.push((a * from.0 + b * bow.0 + c * to.0, a * from.1 + b * bow.1 + c * to.1));
                }
                d.stroke(arc, Pen::PROJECTION, INK, None, false);
                note_head(d, &t, bow, to);
            }
        }
    }
}

/// Where an annotation instance's own millimetres land: its `at`, turned and, mirrored, reflected, and how many model (or
/// paper) millimetres one of its own is. Its labels stay readable: `text` places them without the mirror.
#[derive(Clone, Copy)]
struct AnnotationPlace {
    at: P2,
    angle: f64,
    mirrored: bool,
    k: f64,
}

impl AnnotationPlace {
    fn point(self, q: P2) -> P2 {
        let (sin, cos) = self.angle.to_radians().sin_cos();
        let q = P2(q.0, if self.mirrored { -q.1 } else { q.1 });
        P2(self.at.0 + (q.0 * cos - q.1 * sin) * self.k, self.at.1 + (q.0 * sin + q.1 * cos) * self.k)
    }

    /// A label's anchor, mirrored with the rest of the symbol; its lettering is drawn upright at it.
    fn text(self, q: P2) -> P2 {
        self.point(q)
    }
}

/// An annotation family's instance: its fills, lines, arcs, dots and labels, laid out in the family's millimetres. On a
/// sheet one of them is a paper millimetre; in a view it is `scale_with_view`: a paper millimetre, grown by the view's
/// scale, or a model millimetre as it is.
pub(crate) fn annotation_symbol(d: &mut Drawing, m: &Model, a: &Annotation, sheet: bool) {
    let Some(f) = m.families.get(&a.family) else { return };
    // A title block is drawn so too where something stands one in (the Family Editor's canvas); a project's check lets
    // only an annotation family be placed as a symbol.
    if !f.is_paper() {
        return;
    }
    // A title block's labels read its sheet and the project ([`crate::family::title_block::values_on`]).
    let values = if f.is_title_block() { crate::family::title_block::values_on(m, a, f) } else { f.values(&a.type_name, &a.given()) };
    let values = match values {
        Ok(v) => v,
        Err(e) => {
            note_once(d, format!("annotation {}: {e}", a.family));
            return;
        }
    };
    let k = if sheet || !f.paper_scale() { 1.0 } else { scale_of(m, a.view) };
    annotation_marks(d, m, &a.family, f, &values, a.at, a.turn(), a.mirrored, k);
}

/// The paper marks of `family` at `at`, turned by `angle` degrees, in `k` model millimetres a family
/// millimetre: what a placed annotation and a heading's family both draw. `name` is the family's
/// name in the project, for messages.
#[allow(clippy::too_many_arguments)]
pub(crate) fn annotation_marks(
    d: &mut Drawing,
    m: &Model,
    name: &str,
    family: &crate::family::Family,
    values: &BTreeMap<String, crate::family::Val>,
    at: P2,
    angle: f64,
    mirrored: bool,
    k: f64,
) {
    match crate::family::annotation::marks_indexed(family, values) {
        Ok(marks) => draw_marks(d, m, name, family, &marks, at, angle, mirrored, k),
        Err(e) => note_once(d, format!("annotation {name}: {e}")),
    }
}

/// [`annotation_marks`], of `marks` worked out already.
#[allow(clippy::too_many_arguments)]
fn draw_marks(
    d: &mut Drawing,
    m: &Model,
    name: &str,
    family: &crate::family::Family,
    marks: &[(usize, crate::family::annotation::PaperMark)],
    at: P2,
    angle: f64,
    mirrored: bool,
    k: f64,
) {
    let text_angle = if family.text_upright {
        0.0
    } else if family.text_rotates {
        upright(angle)
    } else {
        angle
    };
    // The colour symbol `i` gives itself, which it draws in instead of its line style's, filled region type's or text type's.
    let own = |i: usize| family.symbols.get(i).and_then(|y| y.color);
    let place = AnnotationPlace { at, angle, mirrored, k };
    let px_per_unit = k * d.view.scale;
    // Fills first, so a mask hides the model under the rest of the symbol.
    for (i, mark) in marks {
        let crate::family::annotation::PaperMark::Fill { shape, type_name, style } = mark else { continue };
        let shape = shape.map(|p| place.point(p));
        // Filled as a drafting filled region is, by its type (none, Solid Black), in its symbol's colour where it gives one.
        let t = m.region_types.get(type_name.as_deref().unwrap_or(crate::fills::SOLID_BLACK));
        let masking =
            t.is_some_and(|t| t.masking) || type_name.as_deref().is_some_and(|n| n.trim().eq_ignore_ascii_case(crate::fills::MASKING));
        let solid = crate::fills::FillPattern::default();
        let mut layers = t.map(|t| region_layers(m, t, own(*i), None)).unwrap_or_default();
        if layers.is_empty() && !masking {
            let [r, g, b] = own(*i).unwrap_or_default();
            layers.push((&solid, Rgb(r, g, b)));
        }
        paint_regions(
            d,
            m,
            &shape.regions,
            &RegionFill { layers, masking, placed: (P2(0.0, 0.0), 0.0), part: Part::Pattern, foreground: false },
        );
        region_boundary(d, m, &shape.lines, style.as_deref(), own(*i), |p| p);
        if let Some(n) = style
            && !m.line_styles.contains_key(n)
        {
            note_once(d, format!("annotation `{name}`: there's no line style `{n}`; its boundary is drawn in none"));
        }
    }
    for (i, mark) in marks {
        let ink = own(*i).map_or(INK, |[r, g, b]| Rgb(r, g, b));
        match mark {
            crate::family::annotation::PaperMark::Fill { .. } | crate::family::annotation::PaperMark::Dot { .. } => {
                if let crate::family::annotation::PaperMark::Dot { centre, radius } = mark {
                    let (x, y) = (place.point(*centre), *radius * k);
                    // A disc, not a square: a plan's dot is round at any zoom.
                    let ring: Vec<P2> = (0..24)
                        .map(|j| {
                            let (s, c) = (std::f64::consts::TAU * f64::from(j) / 24.0).sin_cos();
                            P2(x.0 + y * c, x.1 + y * s)
                        })
                        .collect();
                    d.fill(&[ring], ink);
                }
            }
            crate::family::annotation::PaperMark::Line { pts, style } => {
                let pts: Vec<P2> = pts.iter().map(|p| place.point(*p)).collect();
                match style.as_deref().and_then(|n| m.line_styles.get(n)) {
                    Some(st) => {
                        let mut st = st.clone();
                        st.color = own(*i).unwrap_or(st.color);
                        d.styled(m, &st, pts.iter().map(|p| d.view.px(*p)).collect(), false);
                    }
                    None => d.line(&pts, Pen::FINE, ink, false),
                }
                if let Some(n) = style
                    && !m.line_styles.contains_key(n)
                {
                    note_once(d, format!("annotation `{name}`: there's no line style `{n}`; Thin Lines is used"));
                }
            }
            crate::family::annotation::PaperMark::Label {
                at: label_at,
                height,
                text,
                align,
                text_type,
                valign,
                wrap,
                angle: own_angle,
                ..
            } => {
                let anchor = place.text(*label_at);
                let turned = text_angle + own_angle;
                let typed = text_type.as_deref().and_then(|n| family.text_type(m, n));
                let color = own(*i).or(typed.map(|t| t.color)).map_or(INK, |[r, g, b]| Rgb(r, g, b));
                match typed {
                    Some(t) => {
                        let (layout, along, down) = typed_label(t, text, *wrap, *align, *valign);
                        let at = NoteFrame { at: d.view.px(anchor), k: px_per_unit as f32, angle: -(turned.to_radians() as f32) };
                        let frame = NoteFrame { at: at.px((-along, -down)), ..at };
                        text_background(d, t, &layout, frame);
                        lettering(d, &layout, frame, color);
                        if t.border {
                            let [l, top, r, b] = layout.frame(t.border_offset);
                            let ring = [(l, top), (r, top), (r, b), (l, b)].into_iter().map(|p| frame.px(p)).collect();
                            d.stroke(ring, t.border_pen, color, None, true);
                        }
                    }
                    None => {
                        if let Some(n) = text_type {
                            note_once(d, format!("annotation `{name}`: there's no text type `{n}`; its lettering is used"));
                        }
                        let (sin, cos) = turned.to_radians().sin_cos();
                        for line in crate::family::lettering(text, *label_at, *height, *align) {
                            let pts: Vec<P2> = line
                                .iter()
                                .map(|p| {
                                    let d = *p - *label_at;
                                    P2(anchor.0 + (d.0 * cos - d.1 * sin) * k, anchor.1 + (d.0 * sin + d.1 * cos) * k)
                                })
                                .collect();
                            d.line(&pts, Pen::FINE, color, false);
                        }
                    }
                }
            }
        }
    }
}

/// A label lettered in text type `t`: its layout, its lines aligned by `align` and wrapped at `wrap`, and its point in the
/// layout's millimetres (x right, y down from its top left): how far along its widest line, and how far down (its top, middle
/// or bottom by `valign`).
fn typed_label(
    t: &crate::text::TextType,
    text: &str,
    wrap: Option<f64>,
    align: crate::family::Align,
    valign: crate::family::VAlign,
) -> (crate::text::Layout, f64, f64) {
    let shown = match wrap {
        Some(w) => wrap_text(t, text, w),
        None => text.to_string(),
    };
    let mut layout = crate::text::layout(t, &shown, &crate::text::styles(t, &shown, false, &[]));
    let along = align_lines(&mut layout, align);
    let down = match valign {
        crate::family::VAlign::Top => 0.0,
        crate::family::VAlign::Middle => layout.height / 2.0,
        crate::family::VAlign::Bottom => layout.height,
    };
    (layout, along, down)
}

/// The four corners of what label `mark` of annotation family `family` takes, standing at the family's origin unturned, in
/// its millimetres (y up): the frame of its lettering in its text type, turned with it, or the box of its strokes in the
/// family's own lettering. What the Family Editor picks a text by and boxes it in. None for a mark that isn't a label.
pub fn annotation_label_corners(m: &Model, family: &crate::family::Family, mark: &crate::family::annotation::PaperMark) -> Option<[P2; 4]> {
    let crate::family::annotation::PaperMark::Label { at, height, text, align, text_type, angle, .. } = mark else {
        return None;
    };
    let turn = *angle;
    match annotation_label_layout(m, family, mark) {
        Some((layout, frame)) => {
            let [l, top, r, b] = layout.frame(0.0);
            Some([(l, top), (r, top), (r, b), (l, b)].map(|q| {
                let (x, y) = frame.px(q);
                P2(f64::from(x), -f64::from(y))
            }))
        }
        None if text_type.as_deref().and_then(|n| family.text_type(m, n)).is_some() => None,
        None => {
            let pts: Vec<P2> = crate::family::lettering(text, *at, *height, *align).into_iter().flatten().collect();
            let lo = pts.iter().fold(P2(f64::INFINITY, f64::INFINITY), |a, p| P2(a.0.min(p.0), a.1.min(p.1)));
            let hi = pts.iter().fold(P2(f64::NEG_INFINITY, f64::NEG_INFINITY), |a, p| P2(a.0.max(p.0), a.1.max(p.1)));
            if !(lo.0.is_finite() && hi.0.is_finite()) {
                return None;
            }
            let (sin, cos) = turn.to_radians().sin_cos();
            let turned = |p: P2| {
                let d = p - *at;
                P2(at.0 + d.0 * cos - d.1 * sin, at.1 + d.0 * sin + d.1 * cos)
            };
            Some([lo, P2(hi.0, lo.1), hi, P2(lo.0, hi.1)].map(turned))
        }
    }
}

/// The four corners of label `mark`'s box, standing at the family's origin unturned, in its millimetres (y up): bottom left,
/// bottom right, top right and top left as it stands unturned. As wide as its wrap, else its lettering, and as tall as its
/// box's height, else its lettering, standing on its point as its Align and Vertical Align say
/// (`family::annotation::text_box`). What the Family Editor resizes by its grips, snaps to and picks a text by. None for a
/// mark that isn't a label, or one whose lettering can't be laid out.
pub fn annotation_label_box(m: &Model, family: &crate::family::Family, mark: &crate::family::annotation::PaperMark) -> Option<[P2; 4]> {
    let crate::family::annotation::PaperMark::Label { at, align, valign, wrap, box_height, angle, .. } = mark else {
        return None;
    };
    let size = || {
        let c = annotation_label_corners(m, family, mark)?;
        Some((c[0].dist(c[1]), c[1].dist(c[2])))
    };
    let (width, height) = match (wrap, box_height) {
        (Some(w), Some(h)) => (*w, *h),
        (w, h) => {
            let (lw, lh) = size()?;
            (w.unwrap_or(lw), h.unwrap_or(lh))
        }
    };
    Some(crate::family::annotation::text_box(*at, *align, *valign, width, height, *angle))
}

/// Label `mark` of annotation family `family` as its text type lays it out, standing at the family's origin unturned: its
/// layout, and the frame that puts the layout's millimetres (x right, y down from its top left) in the family's with their y
/// turned over (the frame's `(x, y)` is the family's `P2(x, -y)`). None for a mark that isn't a label in a text type. What the
/// Family Editor writes a text by on the canvas: its caret and its selection on its letters.
pub fn annotation_label_layout(
    m: &Model,
    family: &crate::family::Family,
    mark: &crate::family::annotation::PaperMark,
) -> Option<(crate::text::Layout, NoteFrame)> {
    let crate::family::annotation::PaperMark::Label { at, text, align, text_type, valign, wrap, angle, .. } = mark else {
        return None;
    };
    let t = text_type.as_deref().and_then(|n| family.text_type(m, n))?;
    let (layout, along, down) = typed_label(t, text, *wrap, *align, *valign);
    let point = NoteFrame { at: (at.0 as f32, -at.1 as f32), k: 1.0, angle: -(angle.to_radians() as f32) };
    Some((layout, NoteFrame { at: point.px((-along, -down)), ..point }))
}

/// Symbols `only` of annotation family `family` (by their places in it) drawn with `values` as `template` draws the family
/// standing at its origin at 1 : 1, each piece owned by `owner`: what the Family Editor draws over its view for what is
/// selected, so the canvas lights it as a project's canvas lights a selected element.
pub fn annotation_symbols(
    template: &Drawing,
    m: &Model,
    family: &crate::family::Family,
    values: &BTreeMap<String, crate::family::Val>,
    only: &[usize],
    owner: Id,
) -> Drawing {
    let mut d = Drawing::new(template.view);
    (d.k, d.paper, d.detail, d.weights) = (template.k, template.paper, template.detail, template.weights);
    let mut f = family.clone();
    f.symbols = only.iter().filter_map(|i| family.symbols.get(*i).cloned()).collect();
    d.owner = Some(owner);
    annotation_marks(&mut d, m, "", &f, values, P2(0.0, 0.0), 0.0, false, 1.0);
    d.owner = None;
    d
}

/// How far past vertical, degrees, lettering still reads from the bottom up: a wall drawn a hair off vertical, or turned there
/// by rounding, reads as the vertical ones beside it do, whichever way it was drawn.
const VERTICAL: f64 = 1.0;

/// Lettering's angle kept readable, and never turned from the line it lies along: its top points up, or left when it is
/// vertical (within [`VERTICAL`]), so all vertical lettering reads from the bottom up, never down, whatever side an elevation
/// looks from.
fn upright(mut angle: f64) -> f64 {
    angle %= 360.0;
    if angle > 180.0 {
        angle -= 360.0;
    }
    if angle > 90.0 + VERTICAL {
        angle -= 180.0;
    }
    if angle <= -90.0 + VERTICAL {
        angle += 180.0;
    }
    angle
}

/// Draw a heading's annotation family at `at`, turned by `angle`: its instance parameters, the
/// owner values its bindings read, and its built-in text as `heading_text`. False when the heading
/// has no family, or it can't be drawn, so the caller draws its built-in mark instead.
#[allow(clippy::too_many_arguments)]
fn heading_family(
    d: &mut Drawing,
    m: &Model,
    h: &crate::headings::Heading,
    owner: &BTreeMap<&str, String>,
    default: &str,
    at: P2,
    angle: f64,
    view: Option<Guid>,
    paper: bool,
) -> bool {
    heading_family_at(d, m, h, owner, default, at, angle, view, paper, false)
}

/// [`heading_family`]; with `flip`, its mirror image about the upright through `at`, its lettering still reading left to right.
#[allow(clippy::too_many_arguments)]
fn heading_family_at(
    d: &mut Drawing,
    m: &Model,
    h: &crate::headings::Heading,
    owner: &BTreeMap<&str, String>,
    default: &str,
    at: P2,
    angle: f64,
    view: Option<Guid>,
    paper: bool,
    flip: bool,
) -> bool {
    let Some(family) = m.heading_family(h) else { return false };
    let values = match m.heading_values(h, owner, default) {
        Ok(v) => v,
        Err(e) => {
            note_once(d, e);
            return false;
        }
    };
    let k = if paper || !family.paper_scale() { 1.0 } else { view.map_or(1.0, |v| scale_of(m, v)) };
    let offset = h.family.as_ref().map_or([0.0, 0.0], |h| h.offset);
    let out = if flip { -1.0 } else { 1.0 };
    let at = P2(at.0 + out * offset[0] * k, at.1 + offset[1] * k);
    let name = h.family.as_ref().map_or("annotation", |f| f.family.as_str());
    if !flip {
        annotation_marks(d, m, name, family, &values, at, angle, false, k);
        return true;
    }
    match crate::family::annotation::marks_indexed(family, &values) {
        Ok(marks) => {
            let marks: Vec<_> = marks.into_iter().map(|(i, mark)| (i, mark.flipped())).collect();
            draw_marks(d, m, name, family, &marks, at, angle, false, k);
        }
        Err(e) => note_once(d, format!("annotation {name}: {e}")),
    }
    true
}

/// The owner values the heading of section `id`, `v`, binds: what [`Model::section_values`] says of it, and `{scale}`.
fn section_values(m: &Model, id: Id, v: &Section, view: Option<Guid>) -> BTreeMap<&'static str, String> {
    let mut values = m.section_values(m.elements.guid(id), v);
    values.insert("scale", view.map_or_else(|| "1:100".to_string(), |id| format!("1:{}", scale_of(m, id))));
    values
}

/// The owner values an elevation heading binds: `{number}`, `{name}`, `{type}`, `{scale}`.
fn elevation_values(m: &Model, v: &Section, view: Option<Guid>) -> BTreeMap<&'static str, String> {
    let t = m.elevation_type(v);
    let scale = view.map_or_else(|| "1:100".to_string(), |id| format!("1:{}", scale_of(m, id)));
    BTreeMap::from([
        ("number", v.number.as_deref().map(|n| t.numbering.format(n)).unwrap_or_default()),
        ("name", v.name.clone()),
        ("type", v.type_name.clone().unwrap_or_else(|| crate::headings::DEFAULT_ELEVATION.to_string())),
        ("scale", scale),
    ])
}

/// The owner values a level heading binds: `{name}`, `{level}`, `{value}`, `{elevation}`, `{type}`, `{scale}`.
pub(crate) fn level_values(m: &Model, l: &crate::model::Level, scale: f64) -> BTreeMap<&'static str, String> {
    BTreeMap::from([
        ("name", l.name.clone()),
        ("level", l.name.clone()),
        ("value", m.level_elevation_text(l)),
        ("elevation", format!("{}", m.level_shown(l))),
        ("type", l.type_name.clone().unwrap_or_else(|| crate::elevation_types::DEFAULT_LEVEL.to_string())),
        ("scale", format!("1:{scale}")),
    ])
}

/// The owner values a spot elevation binds: `{value}`, `{elevation}`, `{type}`, `{scale}`.
fn spot_values(m: &Model, sp: &crate::model::Spot, scale: f64) -> BTreeMap<&'static str, String> {
    BTreeMap::from([
        ("value", m.elevation_text(sp)),
        ("elevation", m.spot_reads(sp).map(|z| format!("{z}")).unwrap_or_default()),
        ("type", sp.type_name.clone().unwrap_or_else(|| crate::elevation_types::DEFAULT_SPOT.to_string())),
        ("scale", format!("1:{scale}")),
    ])
}

/// The corners of an annotation instance's box, in the view's own terms: what its plan's extent and its picking need.
fn annotation_corners(m: &Model, a: &Annotation) -> Vec<P2> {
    let Some(f) = m.families.get(&a.family).filter(|f| f.is_paper()) else { return Vec::new() };
    let Ok(values) = f.values(&a.type_name, &a.given()) else { return Vec::new() };
    let Ok(Some([lo, hi])) = crate::family::annotation::bounds(m, f, &values) else { return Vec::new() };
    let k = if f.paper_scale() { scale_of(m, a.view) } else { 1.0 };
    let place = AnnotationPlace { at: a.at, angle: a.turn(), mirrored: a.mirrored, k };
    [P2(lo.0, lo.1), P2(hi.0, lo.1), P2(hi.0, hi.1), P2(lo.0, hi.1)].into_iter().map(|p| place.point(p)).collect()
}

/// What of repeating detail `r` a view's extent takes in: the ends of its line, and the corners of the symbols its first repeat
/// and its last draw, which those between lie between.
fn repeat_reach(m: &Model, r: &crate::groups::RepeatingDetail) -> Vec<P2> {
    let mut pts = vec![r.start, r.end];
    for e in r.outer_members(m) {
        if let Element::Annotation(a) = e {
            pts.extend(annotation_corners(m, &a));
        }
    }
    pts
}

/// `text` broken into lines no wider than `width` in the family's millimetres, keeping the lines it has.
/// Each line of `layout` moved along its widest as `align` says (a centred line in the middle of it, a right-aligned one at
/// its end), and how far along the widest line the text's point is: 0, the middle or the end.
pub(crate) fn align_lines(layout: &mut crate::text::Layout, align: crate::family::Align) -> f64 {
    let share = match align {
        crate::family::Align::Left => 0.0,
        crate::family::Align::Center => 0.5,
        crate::family::Align::Right => 1.0,
    };
    let wide = layout.width;
    for line in &mut layout.lines {
        let by = (wide - line.width) * share;
        for c in &mut line.chars {
            c.x += by;
        }
    }
    wide * share
}

fn wrap_text(t: &crate::text::TextType, text: &str, width: f64) -> String {
    wrap_by(text, width, |line| crate::text::layout(t, line, &[]).width)
}

/// `text` in lines no longer than `width` as `long` measures one, parted between words; a word longer than that has a line of its own.
pub(crate) fn wrap_by(text: &str, width: f64, long: impl Fn(&str) -> f64) -> String {
    let mut out = String::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            let candidate = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if !line.is_empty() && long(&candidate) > width {
                out.push_str(&line);
                out.push('\n');
                line = word.to_string();
            } else {
                line = candidate;
            }
        }
        out.push_str(&line);
        out.push('\n');
    }
    out.pop();
    out
}

fn note_once(d: &mut Drawing, note: String) {
    if d.notes.len() < 32 && !d.notes.contains(&note) {
        d.notes.push(note);
    }
}

/// The paper behind `layout` where `frame` puts it, hiding what is drawn under it, when its text type `t` has an opaque
/// background; nothing behind no text.
fn text_background(d: &mut Drawing, t: &crate::text::TextType, layout: &crate::text::Layout, frame: NoteFrame) {
    if t.background != crate::dims::Background::Opaque || layout.width <= 0.0 {
        return;
    }
    let [l, top, r, b] = layout.frame(t.background_offset());
    let ring = [(l, top), (r, top), (r, b), (l, b)].into_iter().map(|p| frame.px(p)).collect();
    d.push(Prim::Fill { rings: vec![ring], color: PAPER });
}

/// `layout` lettered where `frame` puts it, in `color`: a note's text, or a title block's.
pub(crate) fn lettering(d: &mut Drawing, layout: &crate::text::Layout, frame: NoteFrame, color: Rgb) {
    let from = d.prims.len();
    lettering_fallback(d, layout, frame, color);
    let fallback = d.prims.split_off(from);
    d.cut_back(from);
    if !fallback.is_empty() {
        let part = std::mem::replace(&mut d.part, Part::Text);
        d.push(Prim::Text { frame, layout: std::sync::Arc::new(layout.clone()), fallback });
        d.part = part;
    }
}

fn lettering_fallback(d: &mut Drawing, layout: &crate::text::Layout, frame: NoteFrame, color: Rgb) {
    let f = |(x, y): (f32, f32)| frame.px((f64::from(x), f64::from(y)));
    let k = frame.k;
    let part = std::mem::replace(&mut d.part, Part::Text);
    let drawn = layout.drawn();
    for letter in &drawn.fill {
        d.push(Prim::Fill { rings: letter.iter().map(|r| r.iter().copied().map(f).collect()).collect(), color });
    }
    for (pts, width) in drawn.strokes {
        d.push(Prim::Line { pts: pts.into_iter().map(f).collect(), width: (width * k).max(1.0), color, dash: None, closed: false });
    }
    for (a, b) in drawn.underlines {
        d.push(Prim::Line {
            pts: vec![frame.px(a), frame.px(b)],
            width: (drawn.underline_width * k).max(1.0),
            color,
            dash: None,
            closed: false,
        });
    }
    d.part = part;
}

/// Where lettering with its top left at paper point `top_left`, turned `angle` degrees counter-clockwise, lands in `d`.
pub(crate) fn frame_at(d: &Drawing, top_left: P2, angle: f64) -> NoteFrame {
    NoteFrame { at: d.view.px(top_left), k: d.px(sheet::DENSITY as f32), angle: -(angle.to_radians() as f32) }
}

/// Lettering laid out in type `tt`, its top left on paper at `top_left` mm, with its border when the type has one:
/// the same path a note and a title block label take, for text on a sheet such as a viewport's title.
pub(crate) fn formatted_text(d: &mut Drawing, tt: &crate::text::TextType, layout: &crate::text::Layout, top_left: P2) {
    let frame = frame_at(d, top_left, 0.0);
    let color = Rgb(tt.color[0], tt.color[1], tt.color[2]);
    text_background(d, tt, layout, frame);
    lettering(d, layout, frame, color);
    if tt.border {
        let [l, top, r, b] = layout.frame(tt.border_offset);
        let ring = [(l, top), (r, top), (r, b), (l, b)].into_iter().map(|p| frame.px(p)).collect();
        d.stroke(ring, tt.border_pen, color, None, true);
    }
}

/// A spot elevation's mark at pixel `at`: the marker its type draws standing on the point, and the height it reads over a
/// line beside it.
fn spot_mark(d: &mut Drawing, m: &Model, sp: &crate::model::Spot, (x, y): (f32, f32), anchor: P2) {
    let t = m.spot_elevation_type(sp);
    let text = m.spot_heading_text(sp);
    if t.symbol == crate::elevation_types::SpotElevationSymbol::AnnotationFamily && t.heading.family.is_some() {
        let paper = m.sheet(sp.view).is_some();
        let scale = if paper { 1.0 } else { scale_of(m, sp.view) };
        let owner = spot_values(m, sp, scale);
        if heading_family(d, m, &t.heading, &owner, &text, anchor, 0.0, Some(sp.view), paper) {
            return;
        }
    }
    let from = d.prims.len();
    let triangle = t.symbol == crate::elevation_types::SpotElevationSymbol::Triangle;
    // Laid out at k = 1 and grown once with the view below (`d.grow`): `d.px` here would scale it twice.
    let half = if triangle { t.symbol_size as f32 } else { 0.0 };
    let rise = t.symbol_size as f32 * 1.6;
    if triangle {
        d.push(Prim::Fill { rings: vec![vec![(x, y), (x + half, y - rise), (x - half, y - rise)]], color: INK });
    }
    let tt = crate::elevation_types::ElevationLettering::lettering(&t);
    let layout = crate::text::layout(&tt, &text, &crate::text::styles(&tt, &text, false, &[]));
    let (w, h) = (label_width(&layout, &text, sheet::DENSITY as f32), layout.size as f32 * sheet::DENSITY as f32);
    let (tx, ty) = (t.heading.text_offset[0] as f32, t.heading.text_offset[1] as f32);
    let (cx, cy) = (x + 7.0 + w / 2.0 + tx, y - rise - h / 2.0 + ty);
    if triangle {
        // The shelf belongs to the triangle; a rectangle frame or no marker has none.
        d.stroke(vec![(x - half, y - rise), (x + 9.0 + w, y - rise)], Pen::PROJECTION, INK, None, false);
    }
    if t.symbol == crate::elevation_types::SpotElevationSymbol::Rectangle {
        // A rectangle round the label, as Ukrainian drawings mark a level.
        let pad = 2.0;
        let rect = vec![
            (cx - w / 2.0 - pad, cy - h / 2.0 - pad),
            (cx + w / 2.0 + pad, cy - h / 2.0 - pad),
            (cx + w / 2.0 + pad, cy + h / 2.0 + pad),
            (cx - w / 2.0 - pad, cy + h / 2.0 + pad),
        ];
        let paper: Vec<P2> = rect.iter().map(|&p| d.view.mm(p)).collect();
        d.fill(&[paper], PAPER);
        d.stroke(rect, Pen::PROJECTION, INK, None, true);
    }
    draw_label(d, &layout, &text, (cx, cy), tt.color, sheet::DENSITY as f32);
    d.grow(from, (x, y));
}

/// The width, px, `text` takes in `layout` at `k` pixels a paper millimetre: our lettering's own strokes, else its advance.
pub(crate) fn label_width(layout: &crate::text::Layout, text: &str, k: f32) -> f32 {
    if layout.font.eq_ignore_ascii_case(crate::text::LETTERING) {
        font::width(text, layout.size as f32 * k)
    } else {
        layout.width as f32 * k
    }
}

/// `layout` centred on pixel `center`, in its own lettering and colour, laid out at k = 1: the mark that calls it grows it
/// once with the view.
pub(crate) fn draw_label(d: &mut Drawing, layout: &crate::text::Layout, text: &str, center: (f32, f32), color: [u8; 3], k: f32) {
    let ink = Rgb(color[0], color[1], color[2]);
    let (w, h) = (layout.width as f32, layout.size as f32);
    let origin = (center.0 - w * k / 2.0, center.1 - h * k / 2.0);
    let at = |(x, y): (f32, f32)| (origin.0 + x * k, origin.1 + y * k);
    if layout.font.eq_ignore_ascii_case(crate::text::LETTERING) {
        // Our single-stroke lettering is `Drawing::text`'s own: exact, and what every drawing drew before types. Its
        // underline is still drawn from the layout, as the outline fonts' is below.
        d.text(text, center, layout.size as f32 * k, ink);
        let drawn = layout.drawn();
        for (a, b) in &drawn.underlines {
            d.push(Prim::Line {
                pts: vec![at((a.0 as f32, a.1 as f32)), at((b.0 as f32, b.1 as f32))],
                width: (drawn.underline_width * k).max(1.0),
                color: ink,
                dash: None,
                closed: false,
            });
        }
        return;
    }
    // Its capitals' height, as `Drawing::text` centres a label: not the line's descender and leading.
    // `Part::Text` is what tells the canvas to fill these rings by the non-zero rule, holes and all; an ordinary fill
    // triangulates each ring on its own and would blacken a `0`.
    let part = std::mem::replace(&mut d.part, Part::Text);
    let drawn = layout.drawn();
    for glyph in &drawn.fill {
        let rings = glyph.iter().map(|ring| ring.iter().copied().map(at).collect()).collect();
        d.push(Prim::Fill { rings, color: ink });
    }
    for (pts, width) in &drawn.strokes {
        let pts: Vec<(f32, f32)> = pts.iter().copied().map(at).collect();
        d.push(Prim::Line { pts, width: (width * k).max(1.0), color: ink, dash: None, closed: false });
    }
    for (a, b) in &drawn.underlines {
        d.push(Prim::Line {
            pts: vec![at((a.0 as f32, a.1 as f32)), at((b.0 as f32, b.1 as f32))],
            width: (drawn.underline_width * k).max(1.0),
            color: ink,
            dash: None,
            closed: false,
        });
    }
    d.part = part;
}

/// The location's angle is clockwise from project north. The plan's counter-clockwise turn puts true north back up.
fn north_arrow(d: &mut Drawing, m: &Model, at: P2) {
    let (east, north) = (m.site().rotation - d.view.angle).to_radians().sin_cos();
    let (dx, dy) = (east as f32, -north as f32);
    let base = d.view.px(at);
    let zoom = d.k;
    let point = |forward, side| (base.0 + zoom * (forward * dx - side * dy), base.1 + zoom * (forward * dy + side * dx));
    let tip = point(32.0, 0.0);
    d.stroke(vec![base, tip], BY_CATEGORY, INK, None, false);
    d.stroke(vec![point(22.0, -5.0), tip, point(22.0, 5.0)], BY_CATEGORY, INK, None, false);
    d.text("N", point(44.0, 0.0), d.px(10.0), INK);
}

/// A spot slope: from its point an arrow 24 px long pointing downhill, and the fall over it, as `1.5%`; on the level, `0%`
/// alone; `?` while its host has no top there.
fn slope_mark(d: &mut Drawing, at: P2, read: Option<(f64, Option<P2>)>) {
    let from = d.prims.len();
    let (x, y) = d.view.px(at);
    let text = read.map_or_else(|| "?".into(), |(f, _)| format!("{}%", figure(f)));
    let w = font::width(&text, 10.0);
    match read.and_then(|(_, way)| way) {
        Some(way) => {
            // Downhill on paper: the way in plan, as the view turns it, 24 px long.
            let (fx, fy) = d.view.px(at + way * 1000.0);
            let (dx, dy) = (fx - x, fy - y);
            let n = dx.hypot(dy).max(1e-6);
            let (ux, uy) = (dx / n, dy / n);
            let tip = (x + ux * 24.0, y + uy * 24.0);
            d.stroke(vec![(x, y), tip], Pen::PROJECTION, INK, None, false);
            let back = (tip.0 - ux * 6.0, tip.1 - uy * 6.0);
            let side = (-uy * 3.0, ux * 3.0);
            d.push(Prim::Fill {
                rings: vec![vec![tip, (back.0 + side.0, back.1 + side.1), (back.0 - side.0, back.1 - side.1)]],
                color: INK,
            });
            // Its fall beside the arrow's middle, upright.
            d.text(&text, (x + ux * 12.0 + w / 2.0 + 4.0 * uy.abs(), y + uy * 12.0 - 8.0), 10.0, INK);
        }
        None => d.text(&text, (x + w / 2.0 + 4.0, y - 8.0), 10.0, INK),
    }
    d.grow(from, (x, y));
}

/// Each end of a level's line from pixel `a` to `b`, `k` times the size it is laid out at, its jog drawn in: a jog's lengths
/// are paper, cut short where the line is too short for them.
fn level_steps(
    k: f32,
    (a, b): ((f32, f32), (f32, f32)),
    ends: &crate::level_heads::LevelEnds,
    t: &crate::elevation_types::LevelType,
) -> [LevelStep; 2] {
    let jogs = End::ALL.map(|end| ends.jog(t, end));
    // Two jogs share the line; one has it whole.
    let room = if jogs.iter().all(Option::is_some) { (b.0 - a.0) / 2.0 } else { b.0 - a.0 };
    let mm = |x: f64| (x * sheet::DENSITY) as f32 * k;
    let step = |jog: Option<crate::level_heads::Jog>, (x, y): (f32, f32), out: f32| match jog {
        None => LevelStep { head: (x, y), jog: None },
        Some(j) => {
            let (bend, knee, y1) = (mm(j.bend).min(room), mm(j.knee).min(room), y - mm(j.up));
            LevelStep { head: (x, y1), jog: Some([(x - out * bend, y), (x - out * knee, y1)]) }
        }
    };
    let [left, right] = jogs;
    [step(left, a, -1.0), step(right, b, 1.0)]
}

/// An end of a level's line as it is drawn, px: where its head stands, and its jog's bend and knee.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LevelStep {
    pub head: (f32, f32),
    pub jog: Option<[(f32, f32); 2]>,
}

/// What a view draws at an end of a level's line, for a front end's controls there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LevelMark {
    pub end: End,
    /// Whether it has a head.
    pub on: bool,
    pub step: LevelStep,
    /// How far its head reaches past `step.head`, px; 0 without one.
    pub past: f32,
    /// Pixels to a millimetre of paper.
    pub mm: f32,
}

/// Both ends of level `level`'s line in section or elevation `id` through `view`, the line running from `from` to `to` along
/// the view's own, `ends` being what the view says of them. None unless both are there.
pub fn level_marks(
    m: &Model,
    id: impl Key,
    level: impl Key,
    (from, to): (f64, f64),
    ends: &crate::level_heads::LevelEnds,
    view: &View,
) -> Option<[LevelMark; 2]> {
    m.section_geometry(id)?;
    let l = m.level(level)?;
    let (t, k) = (m.level_type(l), annotation(m, id, *view));
    let steps = level_steps(k, (view.px(P2(from, l.elevation)), view.px(P2(to, l.elevation))), ends, &t);
    // Its lettering, and the gap it stands off the line by.
    let past = (head_width(m, l, &t, scale_of(m, id)) + 8.0) * k;
    let mark = |end: End, step: LevelStep| {
        let on = ends.shows(&t, end);
        LevelMark { end, on, step, past: if on { past } else { 0.0 }, mm: sheet::DENSITY as f32 * k }
    };
    let [left, right] = steps;
    Some([mark(End::Left, left), mark(End::Right, right)])
}

/// A level's line, stepped to each head its view jogs. Its first and last points are where its heads stand.
pub fn level_line([left, right]: [LevelStep; 2]) -> Vec<(f32, f32)> {
    let mut line = vec![left.head];
    line.extend(left.jog.into_iter().flat_map(|[bend, knee]| [knee, bend]));
    line.extend(right.jog.into_iter().flatten());
    line.push(right.head);
    line.dedup();
    line
}

/// Level `l`'s head at pixel `at`, `end` of its line in section or elevation `view`: its family, else its marker and its
/// name over its height. At the left it is the right's mirror image, its lettering still reading left to right. It reads the
/// level's own height wherever a jog put it.
fn level_head(
    d: &mut Drawing,
    m: &Model,
    view: impl Key,
    l: &crate::model::Level,
    t: &crate::elevation_types::LevelType,
    end: End,
    at: (f32, f32),
) {
    let out = end.out() as f32;
    if t.symbol == crate::elevation_types::LevelSymbol::AnnotationFamily && t.heading.family.is_some() {
        let owner = level_values(m, l, scale_of(m, view));
        let place = d.view.mm(at);
        if heading_family_at(d, m, &t.heading, &owner, &m.level_heading_text(l), place, 0.0, Some(m.guid(view)), false, end == End::Left) {
            return;
        }
    }
    level_marker(d, at, t);
    let past = 8.0 + if t.symbol == crate::elevation_types::LevelSymbol::None { 0.0 } else { t.symbol_size as f32 };
    let k = d.px(sheet::DENSITY as f32);
    let gap = d.px((crate::level_heads::GAP * sheet::DENSITY) as f32);
    let tt = crate::elevation_types::ElevationLettering::lettering(t);
    let (ox, oy) = (d.px(t.heading.text_offset[0] as f32), d.px(t.heading.text_offset[1] as f32));
    let mut label = |text: &str, above: bool| {
        let layout = crate::text::layout(&tt, text, &crate::text::styles(&tt, text, false, &[]));
        let w = label_width(&layout, text, k);
        let h = layout.size as f32 * k;
        // The lines stand clear of the level line by their own height, so a bigger type never reaches the other line.
        let y = if above { at.1 - gap - h / 2.0 } else { at.1 + gap + h / 2.0 };
        let center = (at.0 + out * (d.px(past) + w / 2.0 + ox), y + oy);
        draw_label(d, &layout, text, center, tt.color, k);
    };
    if t.heading.label.is_some() {
        label(&m.level_heading_text(l), false);
    } else {
        if t.show_name {
            label(&l.name, true);
        }
        label(&m.level_elevation_text(l), false);
    }
}

/// A level's label marker at the end `at` of its line: an open triangle pointing down, or a circle, as its type says.
fn level_marker(d: &mut Drawing, (x, y): (f32, f32), t: &crate::elevation_types::LevelType) {
    let size = d.px(t.symbol_size as f32);
    match t.symbol {
        crate::elevation_types::LevelSymbol::None => {}
        crate::elevation_types::LevelSymbol::Triangle => {
            d.stroke(vec![(x, y), (x - size / 2.0, y - size), (x + size / 2.0, y - size)], Pen::PROJECTION, INK, None, true);
        }
        crate::elevation_types::LevelSymbol::AnnotationFamily => {}
        crate::elevation_types::LevelSymbol::Circle => {
            let r = size / 2.0;
            let ring: Vec<(f32, f32)> = (0..32)
                .map(|i| {
                    (
                        x + r * (f64::from(i) * std::f64::consts::PI / 16.0).cos() as f32,
                        y + r * (f64::from(i) * std::f64::consts::PI / 16.0).sin() as f32,
                    )
                })
                .collect();
            d.stroke(ring, Pen::PROJECTION, INK, None, true);
        }
    }
}

/// A tag: a door's mark in a box, a window's in a hexagon, over a paper fill; any other element's label as plain
/// text over a paper fill; with a leader, a line to the point it names.
fn tag(d: &mut Drawing, m: &Model, t: &Tag, rooms: &crate::rooms::Rooms, preview: bool) {
    if let Some(span) = t.span {
        return framing_callout(d, m, t, span);
    }
    let Some(anchor) = m.tag_anchor(t) else { return };
    let turn = tag_turn(m, t, d.view.angle);
    tag_at(d, m, t, rooms, (anchor, turn), preview);
}

/// How far a tag's lettering is turned on its view, degrees counter-clockwise: none when it is Horizontal, a right angle when
/// Vertical, and for Model its member's or host's direction ([`Model::tag_along`]; level in the model without one), as the view turns
/// the model. Read from the bottom or the
/// right, it is never upside down ([`upright`]). In a section or an elevation Model is along its host as the view sees it.
pub fn tag_turn(m: &Model, t: &Tag, view_angle: f64) -> f64 {
    if t.orientation == TagOrientation::Model
        && let Some(v) = t.view.filter(|v| m.vertical_view(*v)).and_then(|v| m.section_geometry(v))
    {
        return tag_turn_in(m, t, &v);
    }
    let turn = match t.orientation {
        TagOrientation::Horizontal => 0.0,
        TagOrientation::Vertical => 90.0,
        TagOrientation::Model => {
            let along = m.tag_along(t).unwrap_or(0.0);
            along + if view_angle.is_finite() { view_angle } else { 0.0 }
        }
    };
    if turn.is_finite() { upright(turn) } else { 0.0 }
}

/// [`tag_turn`] of a Model tag in section or elevation `v`: along its host as the view sees it, which for a run (a raked beam, a sloped pipe) is its slope and for anything that runs level is level.
fn tag_turn_in(m: &Model, t: &Tag, v: &Section) -> f64 {
    let along = (v.end - v.start).unit();
    let turn = m
        .elements
        .get(t.host)
        .and_then(|e| m.run_geom(e))
        .map(|g| (g.b[0] - g.a[0], g.b[1] - g.a[1], g.b[2] - g.a[2]))
        .map(|(dx, dy, dz)| (P2(dx, dy).dot(along), dz))
        .filter(|(x, z)| x.hypot(*z) > TOL)
        .map_or(0.0, |(x, z)| z.atan2(x).to_degrees());
    if turn.is_finite() { upright(turn) } else { 0.0 }
}

/// Tag `t`, pointing at `anchor` (a point of the drawing's view), its head at `anchor` and its offset, its lettering turned
/// `turn` degrees counter-clockwise on the view, its box or hexagon with it.
fn tag_at(d: &mut Drawing, m: &Model, t: &Tag, rooms: &crate::rooms::Rooms, (anchor, turn): (P2, f64), preview: bool) {
    let words = m.tag_words(t, rooms);
    let place = t.offset.unwrap_or_else(|| m.tag_usual_place(t));
    let head = anchor + place;
    let ring = tag_ring(m, t, &words);
    let own = tag_outside(m, t, &words, &ring);
    let mm = spots::paper_mm(d);
    // On clear paper the leader stops at the words' outline; on solid paper their background hides the rest, but for a preview's, which
    // is drawn as outlines alone. A family's own fills hide what they hide, so its leader stops too.
    let clear = preview || m.tag_type(t).is_some_and(|ty| ty.family.is_some() || ty.background == crate::tag_types::TagBackground::Clear);
    if let Some(line) = tag_leader_line(m, t, &words, (anchor, place), (&ring, &own), (mm, turn - d.view.angle), clear) {
        d.line(&line, Pen::PROJECTION, INK, false);
        if let (Some(ty), &[end, next, ..]) = (m.tag_type(t), line.as_slice())
            && end.dist(next) > 1e-9
        {
            let head = (ty.leader_arrowhead, Pen::PROJECTION);
            spots::arrowhead(d, head, end, (end - next).unit(), ty.arrowhead_size * mm, INK);
        }
    }
    let (x, y) = d.view.px(head);
    let from = d.prims.len();
    if let Some(ty) = m.tag_type(t)
        && let (Some(hf), Some(family)) = (&ty.family, ty.drawn_by(m))
    {
        // Turned on the page whichever way the view is turned: drawn in the view as if it weren't, its origin where it was.
        let view = d.view;
        let (s, c) = view.angle.to_radians().sin_cos();
        let (dx, dy) = (head.0 - view.cx, head.1 - view.cy);
        let at = if view.angle == 0.0 { head } else { P2(view.cx + dx * c - dy * s, view.cy + dx * s + dy * c) };
        d.view.angle = 0.0;
        annotation_marks(d, m, &hf.family, family, &words.values, at, turn, false, mm);
        d.view = view;
        let from = d.prims.len();
        own_words(d, &own, (x, y), turn, INK, ty.background == crate::tag_types::TagBackground::Solid);
        d.grow(from, (x, y));
        return;
    }
    if let Some(ty) = m.tag_type(t) {
        typed_tag(d, m, ty, &words, (x, y), turn, &ring);
        let ink = ty.text_type.as_ref().and_then(|n| m.text_types.get(n)).map_or(INK, |tt| Rgb(tt.color[0], tt.color[1], tt.color[2]));
        own_words(d, &own, (x, y), turn, ink, ty.background == crate::tag_types::TagBackground::Solid);
        d.grow(from, (x, y));
        return;
    }
    // Counter-clockwise on a screen whose y runs down.
    let (s, c) = sin_cos_degrees(turn);
    let ring: Vec<(f32, f32)> = ring.into_iter().map(|(a, b)| (x + a * c + b * s, y - a * s + b * c)).collect();
    d.push(Prim::Fill { rings: vec![ring.clone()], color: PAPER });
    // Openings' marks sit in a box or a hexagon; anything else's label is plain text.
    if matches!(m.elements.get(t.host), Some(Element::Door(_) | Element::Window(_))) {
        d.stroke(ring, Pen::PROJECTION, INK, None, true);
    }
    let lines: Vec<&str> = words.text.split('\n').collect();
    for (k, line) in lines.iter().enumerate() {
        let down = (k as f32 - (lines.len() - 1) as f32 / 2.0) * TAG_LINE;
        d.text_turned(line, (x + down * s, y + down * c), LABEL, -(turn.to_radians() as f32), INK);
    }
    own_words(d, &own, (x, y), turn, INK, true);
    d.grow(from, (x, y));
}

/// The box [left, top, right, bottom] about tag `t`'s words as drawing `d` shows them, from the point `at` it names, y down: in the
/// pixels its annotation is drawn in before [`Drawing::grow`] scales it.
pub(crate) fn tag_box(d: &Drawing, m: &Model, t: &Tag, rooms: &crate::rooms::Rooms, at: P2) -> [f32; 4] {
    let (from, to) = (d.view.px(at), d.view.px(at + m.tag_place(t)));
    let k = if d.k > 0.0 { d.k } else { 1.0 };
    let (x, y) = ((to.0 - from.0) / k, (to.1 - from.1) / k);
    let (s, c) = sin_cos_degrees(tag_turn(m, t, d.view.angle));
    let words = m.tag_words(t, rooms);
    let mut outline = tag_ring(m, t, &words);
    let own = tag_outside(m, t, &words, &outline);
    outline.extend(own.iter().flat_map(own_box));
    (outline.into_iter().map(|(a, b)| (x + a * c + b * s, y - a * s + b * c)))
        .fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, (x, y)| [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)])
}

/// Tag `t`'s own words outside its shape, whose outline is `ring`; none for one of no shape, which has them among its lines.
fn tag_outside(m: &Model, t: &Tag, words: &Words, ring: &[(f32, f32)]) -> Vec<Outside> {
    if let Some(ty) = m.tag_type(t) {
        return ty.outside(m, words);
    }
    let half = ring.iter().fold((0.0f32, 0.0f32), |h, p| (h.0.max(p.0.abs()), h.1.max(p.1.abs())));
    words.outside(None, P2(f64::from(half.0), f64::from(half.1)) * (1.0 / sheet::DENSITY), Some(5.0 / sheet::DENSITY))
}

/// The box about `word`, as [`tag_ring`] gives a tag's.
fn own_box(word: &Outside) -> [(f32, f32); 4] {
    let [l, t, r, b] = word.frame().map(|v| (v * sheet::DENSITY) as f32);
    [(l, t), (r, t), (r, b), (l, b)]
}

/// The words `own` of a tag about pixel `(x, y)`, turned `turn` degrees counter-clockwise: on paper where `solid`.
fn own_words(d: &mut Drawing, own: &[Outside], (x, y): (f32, f32), turn: f64, ink: Rgb, solid: bool) {
    const K: f64 = sheet::DENSITY;
    let (s, c) = sin_cos_degrees(turn);
    let at = |(a, b): (f32, f32)| (x + a * c + b * s, y - a * s + b * c);
    let angle = -(turn.to_radians() as f32);
    for word in own {
        if solid {
            d.push(Prim::Fill { rings: vec![own_box(word).map(at).to_vec()], color: PAPER });
        }
        if let Some(l) = &word.laid {
            lettering(d, l, NoteFrame { at: at(((word.left * K) as f32, (word.top * K) as f32)), k: K as f32, angle }, ink);
        } else {
            let middle = ((word.left + word.width / 2.0) * K, (word.top + word.size / 2.0) * K);
            d.text_turned(&word.text, at((middle.0 as f32, middle.1 as f32)), (word.size * K) as f32, angle, ink);
        }
    }
}

/// From one line of a tag of no type to the next, px, its lettering [`LABEL`] high.
const TAG_LINE: f32 = 13.0;

/// The outline of tag `t`'s words `words`, its shape's or a box about them, from their middle: pixels of a sheet's drawing, right and
/// down as they read.
fn tag_ring(m: &Model, t: &Tag, words: &Words) -> Vec<(f32, f32)> {
    let boxed = |w: f32, h: f32| vec![(-w, -h), (w, -h), (w, h), (-w, h)];
    if let Some(ty) = m.tag_type(t)
        && ty.family.is_some()
    {
        let k = sheet::DENSITY;
        let ring = ty.family_outline(m, &words.values).unwrap_or_default();
        return ring.into_iter().map(|p| ((p.0 * k) as f32, (-p.1 * k) as f32)).collect();
    }
    if let Some(ty) = m.tag_type(t) {
        const K: f32 = sheet::DENSITY as f32;
        let (w, h, out) = crate::tag_types::TagType::half(words, &ty.layout(m, words));
        let (w, h, out) = (w as f32 * K, h as f32 * K, out as f32 * K);
        // A door's box is the one a tag of no type has.
        if ty.shape == crate::tag_types::TagShape::Box && matches!(m.elements.get(t.host), Some(Element::Door(_))) {
            return rounded_box(-w, -h, w, h, TAG_RADIUS);
        }
        return ty.shape.outline(w, h, out).unwrap_or_else(|| boxed(w, h));
    }
    let wide = words.text.split('\n').map(|l| font::width(l, LABEL)).fold(0.0, f32::max);
    let (w, h) = ((wide / 2.0 + 5.0).max(8.0), 8.0 + words.text.matches('\n').count() as f32 * TAG_LINE / 2.0);
    match m.elements.get(t.host) {
        Some(Element::Window(_)) => vec![(-w - 4.0, 0.0), (-w, -h), (w, -h), (w + 4.0, 0.0), (w, h), (-w, h)],
        // A door's box has a small radius on its corners.
        Some(Element::Door(_)) => rounded_box(-w, -h, w, h, TAG_RADIUS),
        _ => boxed(w, h),
    }
}

/// Tag `t`'s leader from its end to its words, by its bend: points of the view its anchor is in. None when it draws none. Its words
/// `words`, about `anchor` + `place` and turned `turn` degrees counter-clockwise there, have the outline `ring` ([`tag_ring`]) and
/// `own`, words of its own, outside it, and `mm` is what a mm on paper is. With `clip` it stops at that outline, else in the middle of
/// the words. Where words of its own are in its way it leaves the shape elsewhere ([`clear_of_words`]).
fn tag_leader_line(
    m: &Model,
    t: &Tag,
    words: &Words,
    (anchor, place): (P2, P2),
    (ring, own): (&[(f32, f32)], &[Outside]),
    (mm, turn): (f64, f64),
    clip: bool,
) -> Option<Vec<P2>> {
    if !m.tag_leads(t, place, words) {
        return None;
    }
    let end = m.tag_end(t, anchor);
    let bend = t.leader_bend.map(|b| anchor + b);
    let head = anchor + place;
    let next = bend.unwrap_or(end);
    // From the middle of the words, right and up as they read.
    let (s, c) = sin_cos_degrees(turn);
    let (right, up) = (P2(f64::from(c), f64::from(s)), P2(-f64::from(s), f64::from(c)));
    let k = mm / sheet::DENSITY;
    let at = |p: P2| head + right * p.0 + up * p.1;
    let read = |&(a, b): &(f32, f32)| P2(f64::from(a) * k, -f64::from(b) * k);
    let ring: Vec<P2> = ring.iter().map(read).collect();
    let to = P2((next - head).dot(right), (next - head).dot(up));
    let far = |n: P2| ring.iter().map(|p| p.dot(n)).fold(0.0, f64::max);
    let start = match t.leader_side {
        Some(side) => at(side.way() * far(side.way())),
        None if clip => {
            let way = to;
            let out = ring
                .iter()
                .zip(ring.iter().cycle().skip(1))
                .filter_map(|(&a, &b)| {
                    let side = b - a;
                    let across = way.cross(side);
                    let (along, on) = (a.cross(side) / across, a.cross(way) / across);
                    (across.abs() > 1e-12 && along >= 0.0 && (-1e-9..=1.0 + 1e-9).contains(&on)).then_some(along)
                })
                .fold(0.0, f64::max);
            // What it runs to is under the words: no line to see.
            if out >= 1.0 && bend.is_none() {
                return None;
            }
            at(way * out.min(1.0))
        }
        None => head,
    };
    if !own.is_empty() {
        let words: Vec<Vec<P2>> = own.iter().map(|w| own_box(w).iter().map(read).collect()).collect();
        let from = P2((start - head).dot(right), (start - head).dot(up));
        // With air about them, so it never reads as a line under one.
        let aired: Vec<Vec<P2>> = (own.iter().zip(&words))
            .map(|(w, about)| {
                let (air, middle) = (0.15 * w.size * sheet::DENSITY * k, about.iter().fold(P2(0.0, 0.0), |sum, p| sum + *p) * 0.25);
                about.iter().map(|p| P2(p.0 + air.copysign(p.0 - middle.0), p.1 + air.copysign(p.1 - middle.1))).collect()
            })
            .collect();
        if aired.iter().any(|w| passes(w, from, to)) {
            // What it runs to is under them.
            if bend.is_none() && words.iter().any(|w| passes(w, to, to)) {
                return None;
            }
            if let Some((from, corner)) = clear_of_words(&ring, &aired, (from, to), (4.0 * k, bend.is_none())) {
                return Some([Some(end), bend, corner.map(at), Some(at(from))].into_iter().flatten().collect());
            }
        }
    }
    Some([Some(end), bend, Some(start)].into_iter().flatten().collect())
}

/// Whether the stretch `a` to `b` goes through the inside of `shape`, which bulges everywhere.
fn passes(shape: &[P2], a: P2, b: P2) -> bool {
    let middle = shape.iter().fold(P2(0.0, 0.0), |sum, p| sum + *p) * (1.0 / shape.len().max(1) as f64);
    let (mut from, mut to) = (0.0f64, 1.0f64);
    for (&p, &q) in shape.iter().zip(shape.iter().cycle().skip(1)) {
        // Out of it, whichever way round it goes.
        let n = (q - p).perp().unit();
        let n = if (middle - p).dot(n) > 0.0 { n * -1.0 } else { n };
        let (off, by) = ((a - p).dot(n) + 1e-6, (b - a).dot(n));
        if by.abs() < 1e-12 {
            if off > 0.0 {
                return false;
            }
        } else if by > 0.0 {
            to = to.min(-off / by);
        } else {
            from = from.max(-off / by);
        }
    }
    from <= to
}

/// Where a leader that would go from `from`, on shape `ring`, to `to` through the boxes `words` leaves instead, clear of them, and the
/// corner it turns on the way. Through the word before or after the shape, it leaves from that word's outer end by a short level run, as a
/// note's does. Else it goes straight from the middle of a side, else from anywhere on the outline; else, where it may turn, level from
/// a side past the words, `gap` clear of them, or from the outer end of a word beside the shape. The shortest of each; none when nothing
/// is clear, or only a long way round.
fn clear_of_words(ring: &[P2], words: &[Vec<P2>], (from, to): (P2, P2), (gap, turns): (f64, bool)) -> Option<(P2, Option<P2>)> {
    let clear = |a: P2, b: P2| !passes(ring, a, b) && !words.iter().any(|w| passes(w, a, b));
    let far = |n: P2| ring.iter().map(|p| p.dot(n)).fold(0.0, f64::max);
    let sides: Vec<P2> = [P2(-1.0, 0.0), P2(1.0, 0.0), P2(0.0, -1.0), P2(0.0, 1.0)].into_iter().map(|n| n * far(n)).collect();
    let shortest = |found: Vec<(f64, P2, Option<P2>)>| found.into_iter().min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, s, c)| (s, c));
    let straight = |starts: &[P2]| shortest(starts.iter().filter(|s| clear(**s, to)).map(|s| (s.dist(to), *s, None)).collect());
    let turned = |starts: &[P2]| {
        let mut found = Vec::new();
        for &s in starts {
            for &corner in words.iter().flatten() {
                for past in [corner.0 - gap, corner.0 + gap] {
                    // Over the word's end, and where a line by its corner to what it runs to is level with the start.
                    let by = past + (to.0 - past) * (s.1 - corner.1) / (to.1 - corner.1);
                    for c in [past, by].into_iter().filter(|x| x.is_finite()).map(|x| P2(x, s.1)) {
                        let long = s.dist(c) + c.dist(to);
                        if long <= 4.0 * to.length() && clear(s, c) && clear(c, to) {
                            found.push((long, s, Some(c)));
                        }
                    }
                }
            }
        }
        shortest(found)
    };
    // The outer end of a word beside the shape.
    let span = |w: &[P2], of: fn(&P2) -> f64| w.iter().map(of).fold((f64::MAX, f64::MIN), |s, v| (s.0.min(v), s.1.max(v)));
    let end = |w: &Vec<P2>| {
        let ((low, high), (l, r)) = (span(w, |p| p.1), span(w, |p| p.0));
        (low < 0.0 && high > 0.0).then_some(P2(if r < 0.0 { l } else { r }, 0.0))
    };
    if let Some(s) = words.iter().filter(|w| passes(w, from, to)).find_map(end) {
        let corner = P2(s.0 + (2.5 * gap).copysign(s.0), 0.0);
        if turns && clear(s, corner) && clear(corner, to) {
            return Some((s, Some(corner)));
        }
        if let Some(found) = straight(&[s]) {
            return Some(found);
        }
    }
    let found = straight(&sides).or_else(|| straight(ring));
    if found.is_some() || !turns {
        return found;
    }
    let ends: Vec<P2> = words.iter().filter_map(end).collect();
    turned(&sides[..2]).or_else(|| straight(&ends)).or_else(|| turned(&ends))
}

/// The leader tag `t` draws in the plan `view` shows, from its end to its words' outline: what a front end puts its grips on.
pub fn tag_leader(m: &Model, view: View, t: &Tag, plan: Id) -> Option<Vec<P2>> {
    let anchor = m.tag_anchor(t)?;
    let words = m.tag_words(t, &crate::rooms::Rooms::new(m));
    let place = t.offset.unwrap_or_else(|| m.tag_usual_place(t));
    let mm = f64::from(annotation(m, plan, view)) / view.scale * sheet::DENSITY;
    let ring = tag_ring(m, t, &words);
    let own = tag_outside(m, t, &words, &ring);
    tag_leader_line(m, t, &words, (anchor, place), (&ring, &own), (mm, tag_turn(m, t, view.angle) - view.angle), true)
}

/// The side of tag `t`'s words that `way`, from their middle in the plan `view` shows, points to.
pub fn tag_side(m: &Model, view: View, t: &Tag, way: P2) -> crate::model::TagSide {
    let along = crate::model::heading(tag_turn(m, t, view.angle) - view.angle);
    crate::model::TagSide::toward(P2(way.dot(along), way.dot(along.perp())))
}

/// The words `words` of a tag of type `ty` about pixel `(x, y)`, turned `turn` degrees counter-clockwise, on its background and
/// in its shape, whose outline is `ring`: in its text type at that type's size on paper, or, with none, as a tag without a type is lettered.
fn typed_tag(
    d: &mut Drawing,
    m: &Model,
    ty: &crate::tag_types::TagType,
    words: &Words,
    (x, y): (f32, f32),
    turn: f64,
    ring: &[(f32, f32)],
) {
    let (s, c) = sin_cos_degrees(turn);
    // Counter-clockwise on a screen whose y runs down.
    let at = |(a, b): (f32, f32)| (x + a * c + b * s, y - a * s + b * c);
    let laid = ty.layout(m, words);
    let tt = ty.text_type.as_ref().and_then(|n| m.text_types.get(n));
    // One pixel to the pixel, as `Drawing::grow` makes the whole tag as big as the view's scale says.
    const K: f32 = sheet::DENSITY as f32;
    let ring: Vec<(f32, f32)> = ring.iter().copied().map(at).collect();
    if ty.background == crate::tag_types::TagBackground::Solid {
        d.push(Prim::Fill { rings: vec![ring.clone()], color: PAPER });
    }
    let ink = tt.map_or(INK, |tt| Rgb(tt.color[0], tt.color[1], tt.color[2]));
    if ty.shape != crate::tag_types::TagShape::None {
        d.stroke(ring, Pen::PROJECTION, ink, None, true);
    }
    let angle = -(turn.to_radians() as f32);
    // Where a line `w` wide starts in lines as wide as `all`, from their middle.
    let left = |w: f32, all: f32| match ty.align {
        crate::family::Align::Left => -all / 2.0,
        crate::family::Align::Center => -w / 2.0,
        crate::family::Align::Right => all / 2.0 - w,
    };
    match &laid {
        Lettering::One(l) => {
            let top_left = at((-(l.width as f32) * K / 2.0, -(l.height as f32) * K / 2.0));
            lettering(d, l, NoteFrame { at: top_left, k: K, angle }, ink);
        }
        Lettering::Lines(stack) => {
            for line in &stack.lines {
                let top = (line.top - stack.height / 2.0) as f32 * K;
                let x0 = left(line.width as f32 * K, stack.width as f32 * K);
                match &line.typed {
                    Some((l, [r, g, b])) => {
                        let top_left = at((x0, top));
                        lettering(d, l, NoteFrame { at: top_left, k: K, angle }, Rgb(*r, *g, *b));
                    }
                    None => {
                        let size = crate::tag_types::SIZE as f32;
                        d.text_turned(&line.text, at((x0 + line.width as f32 * K / 2.0, top + size / 2.0)), size, angle, ink);
                    }
                }
            }
        }
        Lettering::Drawing => {
            let rows: Vec<&str> = words.text.split('\n').collect();
            let (size, pitch) = (crate::tag_types::SIZE as f32, crate::tag_types::PITCH as f32);
            let first = -pitch * (rows.len().saturating_sub(1)) as f32 / 2.0;
            let all = rows.iter().map(|r| font::width(r, size)).fold(0.0, f32::max);
            for (i, row) in rows.iter().enumerate() {
                let w = font::width(row, size);
                d.text_turned(row, at((left(w, all) + w / 2.0, first + pitch * i as f32)), size, angle, ink);
            }
        }
    }
}

/// Angle `a` (radians) turned a half turn where it would read upside down: from the left, or from below.
fn upright_px(mut a: f32) -> f32 {
    if a > std::f32::consts::FRAC_PI_2 {
        a -= std::f32::consts::PI;
    } else if a <= -std::f32::consts::FRAC_PI_2 {
        a += std::f32::consts::PI;
    }
    a
}

/// A framing callout, as framing plans draw a field of joists or rafters (Revit's beam system span tag): a line across the field
/// with a half arrowhead at each end, and what it reads lettered along it, over the line's middle, upright.
fn framing_callout(d: &mut Drawing, m: &Model, t: &Tag, [a, b]: [P2; 2]) {
    let (pa, pb) = (d.view.px(a), d.view.px(b));
    let len = (pb.0 - pa.0).hypot(pb.1 - pa.1);
    if len < 1.0 {
        return;
    }
    // The line is the model's, its ends where the span's are; only its arrowheads and lettering are the paper's, grown by the
    // view's annotation factor each about its own place.
    d.stroke(vec![pa, pb], Pen::PROJECTION, INK, None, false);
    let (ux, uy) = ((pb.0 - pa.0) / len, (pb.1 - pa.1) / len);
    // A half arrowhead at each end, on the same side, as a span's arrows are drawn: 10 px back along the line, 4 px off it.
    let (nx, ny) = (-uy, ux);
    let head = |d: &mut Drawing, tip: (f32, f32), back: f32| {
        let from = d.prims.len();
        let base = (tip.0 - ux * back * 10.0, tip.1 - uy * back * 10.0);
        d.push(Prim::Fill { rings: vec![vec![tip, base, (base.0 + nx * 4.0, base.1 + ny * 4.0)]], color: INK });
        d.grow(from, tip);
    };
    head(d, pb, 1.0);
    head(d, pa, -1.0);
    let text = m.tag_text_with(t, &crate::rooms::Rooms::new(m));
    // Upright: read from the left or from below, whichever way the line was drawn (radians, clockwise on screen).
    let angle = upright_px(uy.atan2(ux));
    let mid = ((pa.0 + pb.0) / 2.0, (pa.1 + pb.1) / 2.0);
    // Its lettering 8 px over the line, on the side up the page as it reads.
    let (sin, cos) = angle.sin_cos();
    let at = (mid.0 + sin * 8.0, mid.1 - cos * 8.0);
    let from = d.prims.len();
    // Cleared of the joists it lies over, as a framing plan masks its callouts: paper a little past the lettering all round.
    let (w, h) = (font::width(&text, 10.0) / 2.0 + 4.0, 8.0);
    let corner = |dx: f32, dy: f32| (at.0 + dx * cos - dy * sin, at.1 + dx * sin + dy * cos);
    d.push(Prim::Fill { rings: vec![vec![corner(-w, -h), corner(w, -h), corner(w, h), corner(-w, h)]], color: PAPER });
    d.text_turned(&text, at, 10.0, angle, INK);
    d.grow(from, mid);
}

/// A rectangle with each corner rounded to radius `r` (px), as a closed ring of points.
fn rounded_box(x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> Vec<(f32, f32)> {
    let r = r.min((x1 - x0) / 2.0).min((y1 - y0) / 2.0).max(0.0);
    let mut ring = Vec::with_capacity(4 * 5);
    // Each corner's centre and the angle its arc starts at, going round clockwise on screen (y down).
    for (cx, cy, start) in [(x1 - r, y0 + r, -PI / 2.0), (x1 - r, y1 - r, 0.0), (x0 + r, y1 - r, PI / 2.0), (x0 + r, y0 + r, PI)] {
        for i in 0..=4 {
            let t = start + f64::from(i) * PI / 8.0;
            ring.push((cx + r * t.cos() as f32, cy + r * t.sin() as f32));
        }
    }
    ring
}

/// A circuit in the plan of its board's level: its home run, a dashed line from its first device toward the board (up to 800 mm,
/// never past the middle) with an arrowhead, and its number in a tag past the head. A circuit with no device, or whose board has no
/// place, is not drawn.
fn circuit_mark(d: &mut Drawing, m: &Model, c: &crate::electrical::Circuit) {
    let Some(from) = c.devices.iter().find_map(|g| m.anchor(*g)) else { return };
    let Some(to) = m.anchor(c.panel) else { return };
    let length = from.dist(to);
    if length < 1.0 {
        return;
    }
    let head = from + (to - from).unit() * (length / 2.0).min(800.0);
    d.dashed(&[from, head], Pen::PROJECTION, INK, false);
    let (a, b) = (d.view.px(from), d.view.px(head));
    let from_prim = d.prims.len();
    let (ux, uy) = arrow(d, a, b);
    // The number, in a tag past the arrowhead.
    let text = c.number.to_string();
    let (x, y) = (b.0 + ux * 16.0, b.1 + uy * 16.0);
    let (w, h) = ((font::width(&text, 10.0) / 2.0 + 5.0).max(8.0), 8.0);
    d.push(Prim::Fill { rings: vec![vec![(x - w, y - h), (x + w, y - h), (x + w, y + h), (x - w, y + h)]], color: PAPER });
    d.text(&text, (x, y), 10.0, INK);
    d.grow(from_prim, (x, y));
}

/// The way a section or elevation looks, on screen (y down).
fn looking_px(view: &View, v: &Section) -> (f32, f32) {
    let (x, y) = view.along(v.looking());
    let n = x.hypot(y).max(1e-12);
    ((x / n) as f32, (y / n) as f32)
}

/// Where view `view` is drawn, as the marks that open it say it: its number on its one sheet and that sheet's current number,
/// `3/A301`. None while it is on no sheet, or has no number there.
fn sheet_reference(m: &Model, view: Guid) -> Option<String> {
    let (port, sheet) = m.placed_on(view)?;
    Some(format!("{}/{}", port.detail_number?, sheet.number))
}

/// The section's reference ([`sheet_reference`]); of a reference section, the section's it opens.
fn section_reference(m: &Model, id: Id) -> Option<String> {
    sheet_reference(m, m.elements.guid(m.section_opened(id)?)?)
}

/// How far a section's or elevation's label moves from its base place, in annotation pixels at `k = 1`: `offset` is mm on
/// paper, x right and y up.
fn label_offset_base(offset: [f64; 2]) -> (f32, f32) {
    let d = sheet::DENSITY as f32;
    (offset[0] as f32 * d, -offset[1] as f32 * d)
}

/// [`label_offset_base`] as a shift in model millimetres through `view`, whose annotation is `k` times its paper size.
fn label_offset_model(view: &View, k: f32, offset: [f64; 2]) -> P2 {
    let (dx, dy) = label_offset_base(offset);
    let a = view.mm((0.0, 0.0));
    view.mm((dx * k, dy * k)) - a
}

/// Where `offset` (mm on paper, x right and y up) moves a section's or elevation's label in the plan of `key`, model mm.
fn plan_label_shift(m: &Model, key: Guid, offset: [f64; 2]) -> P2 {
    if offset == [0.0, 0.0] {
        return P2(0.0, 0.0);
    }
    let scale = scale_of(m, key);
    let (sin, cos) = view_angle(m, key).to_radians().sin_cos();
    let (x, y) = (offset[0] * scale, offset[1] * scale);
    P2(x * cos + y * sin, -x * sin + y * cos)
}

/// A section's line in plan, dashed, with its head at its start (a flag pointing the way it
/// looks, its label and sheet reference behind it) and a tick at its end. Its type says which marks and what text.
fn section_mark(d: &mut Drawing, m: &Model, id: Id, v: &Section, view: Option<Guid>) {
    let (a, b) = (d.view.px(v.start), d.view.px(v.end));
    let t = m.section_type(v);
    let dash = d.note_dash(&[18.0, 5.0]);
    d.stroke(vec![a, b], Pen::MEDIUM, INK, dash, false);
    let (lx, ly) = looking_px(&d.view, v);
    let len = (b.0 - a.0).hypot(b.1 - a.1).max(1e-3);
    let (ux, uy) = ((b.0 - a.0) / len, (b.1 - a.1) / len);
    let text = m.section_heading_text(m.elements.guid(id), v);
    let start_heading = if t.start_marker == crate::headings::SectionMarker::AnnotationFamily {
        t.start_family.clone().map(|family| crate::headings::Heading { family: Some(family), ..Default::default() })
    } else {
        None
    };
    let end_heading = if t.end_marker == crate::headings::SectionMarker::AnnotationFamily {
        t.end_family.clone().map(|family| crate::headings::Heading { family: Some(family), ..Default::default() })
    } else {
        None
    };
    let owner = section_values(m, id, v, view);
    let angle = (v.end - v.start).1.atan2((v.end - v.start).0).to_degrees();
    let shift = label_offset_model(&d.view, d.k, v.label_offset);
    let start_drawn = start_heading.is_some_and(|h| heading_family(d, m, &h, &owner, &text, v.start + shift, angle, view, false));
    let end_drawn = end_heading.is_some_and(|h| heading_family(d, m, &h, &owner, &text, v.end + shift, angle, view, false));
    if !start_drawn {
        let from = d.prims.len();
        match t.start_marker {
            crate::headings::SectionMarker::Flag | crate::headings::SectionMarker::AnnotationFamily => {
                d.push(Prim::Fill {
                    rings: vec![vec![a, (a.0 + ux * 12.0, a.1 + uy * 12.0), (a.0 + lx * 12.0, a.1 + ly * 12.0)]],
                    color: INK,
                });
            }
            crate::headings::SectionMarker::Tick => {
                d.stroke(vec![a, (a.0 + lx * 9.0, a.1 + ly * 9.0)], Pen::MEDIUM, INK, None, false);
            }
            crate::headings::SectionMarker::None => {}
        }
        let ink = Rgb(t.text_color[0], t.text_color[1], t.text_color[2]);
        let size = t.text_size as f32;
        let back = font::width(&text, size) / 2.0 + 8.0;
        let (ox, oy) = label_offset_base(v.label_offset);
        let at = (a.0 - ux * back + t.heading.text_offset[0] as f32 + ox, a.1 - uy * back + t.heading.text_offset[1] as f32 + oy);
        d.text(&text, at, size, ink);
        // Keep the reference close to the head even when a long section name reaches the view edge.
        if let Some(reference) = section_reference(m, id) {
            let back = font::width(&reference, size) / 2.0 + 8.0;
            let line = if uy > 0.0 { -1.4 * size } else { 1.4 * size };
            d.text(&reference, (a.0 - ux * back + t.heading.text_offset[0] as f32 + ox, at.1 + line), size, ink);
        }
        d.grow(from, a);
    }
    if !end_drawn {
        let from = d.prims.len();
        match t.end_marker {
            crate::headings::SectionMarker::Tick | crate::headings::SectionMarker::AnnotationFamily => {
                d.stroke(vec![b, (b.0 + lx * 9.0, b.1 + ly * 9.0)], Pen::MEDIUM, INK, None, false);
            }
            crate::headings::SectionMarker::Flag => {
                d.push(Prim::Fill {
                    rings: vec![vec![b, (b.0 + ux * 12.0, b.1 + uy * 12.0), (b.0 + lx * 12.0, b.1 + ly * 12.0)]],
                    color: INK,
                });
            }
            crate::headings::SectionMarker::None => {}
        }
        d.grow(from, b);
    }
}

/// The rectangle of the fragment a callout shows, on the view it is a fragment of: what it takes, and what moves with its
/// mark. Drawn in the parent's own line, at its annotation's size.
fn detail_boundary(d: &mut Drawing, v: &crate::model::DetailView) {
    let [a, b] = v.region;
    let corners = [a, P2(b.0, a.1), b, P2(a.0, b.1)];
    let pts: Vec<(f32, f32)> = corners.iter().map(|p| d.view.px(*p)).collect();
    d.stroke(pts, Pen::MEDIUM, INK, None, true);
}

/// The callout of detail view `id` in its parent: a circle 8 mm across on the paper, holding its number, and a line to the middle
/// of the fragment it shows. Beside the circle, the reference of the view it opens ([`sheet_reference`]), as at a section's head. It
/// grows with the view's annotation, as a section's mark does.
fn detail_mark(d: &mut Drawing, m: &Model, id: Id, v: &crate::model::DetailView) {
    // Its circle stands where its mark is, or just outside the fragment's north-east corner before it is moved: 4 mm on
    // the paper, as big as the view's annotation.
    let k = d.k;
    let r = (4.0 * sheet::DENSITY) as f32 * k;
    let (at, target) = match v.mark {
        Some(mark) => {
            let target = detail_boundary_point(v.region, mark);
            (d.view.px(mark), d.view.px(target))
        }
        None => {
            let corner = d.view.px(v.region[1]);
            ((corner.0 + 0.9 * r, corner.1 - 0.9 * r), corner)
        }
    };
    // The leader, from the circle's rim to the fragment's boundary: it stops there, never running on to its middle.
    let (dx, dy) = (target.0 - at.0, target.1 - at.1);
    let len = dx.hypot(dy).max(1e-6);
    d.stroke(vec![(at.0 + dx / len * r, at.1 + dy / len * r), target], Pen::MEDIUM, INK, None, false);
    let ring: Vec<(f32, f32)> = (0..40)
        .map(|i| {
            let t = f64::from(i) * PI / 20.0;
            (at.0 + r * t.cos() as f32, at.1 + r * t.sin() as f32)
        })
        .collect();
    d.push(Prim::Fill { rings: vec![ring.clone()], color: PAPER });
    d.stroke(ring, Pen::BUBBLE, INK, None, true);
    // Its number in the circle, as Revit marks a callout; a callout with none yet shows the view's name.
    let text =
        if v.number.trim().is_empty() { v.target.and_then(|t| m.view_name(t)).unwrap_or_else(|| v.label()) } else { v.number.trim() };
    let per_pixel = font::width(text, 1.0).max(1e-6);
    let height = (10.0 * k).min(1.6 * r / per_pixel).max(4.0 * k);
    d.text(text, at, height, INK);
    // On the circle's other side from the leader, over it or under it.
    if let Some(reference) = callout_reference(m, id, v) {
        let size = 10.0 * k;
        let away = if dy > 0.0 { -(r + size) } else { r + size };
        d.text(&reference, (at.0, at.1 + away), size, INK);
    }
}

/// What the callout of detail view `id` prints beside its circle: the reference of the view it opens ([`sheet_reference`]).
fn callout_reference(m: &Model, id: Id, v: &crate::model::DetailView) -> Option<String> {
    sheet_reference(m, v.target.or_else(|| m.elements.guid(id))?)
}

/// What the callout of detail view `id` takes of its plan while it prints a reference: the corners of its boundary, and of the box
/// round its circle and what is lettered beside it ([`detail_mark`]), mm. Nothing without a reference: a plan has never kept room
/// for a callout, whose circle its margin takes.
fn callout_extent(m: &Model, id: Id, v: &crate::model::DetailView) -> Vec<P2> {
    let Some(reference) = callout_reference(m, id, v) else { return Vec::new() };
    let n = scale_of(m, v.parent);
    let (r, size) = (4.0 * n, 10.0 / sheet::DENSITY * n);
    // Upright on the paper, whichever way the plan is turned.
    let (sin, cos) = view_angle(m, v.parent).to_radians().sin_cos();
    let up = |p: P2| P2(p.0 * cos - p.1 * sin, p.0 * sin + p.1 * cos);
    let back = |p: P2| P2(p.0 * cos + p.1 * sin, p.1 * cos - p.0 * sin);
    let (at, target) = match v.mark {
        Some(mark) => (up(mark), up(detail_boundary_point(v.region, mark))),
        None => (up(v.region[1]) + P2(0.9 * r, 0.9 * r), up(v.region[1])),
    };
    let line = at.1 + if target.1 < at.1 { r + size } else { -(r + size) };
    let wide = r.max(f64::from(font::width(&reference, 1.0)) * size / 2.0);
    let (low, high) = ((at.1 - r).min(line - size / 2.0), (at.1 + r).max(line + size / 2.0));
    let corners = |lo: P2, hi: P2| [lo, P2(hi.0, lo.1), hi, P2(lo.0, hi.1)];
    let mark = corners(P2(at.0 - wide, low), P2(at.0 + wide, high)).map(back);
    corners(v.region[0], v.region[1]).into_iter().chain(mark).collect()
}

/// [`callout_extent`] of every callout in a plan that opens view `view`, each point with its plan: what the viewport of that view
/// changes of those plans.
pub(crate) fn callouts_extent(m: &Model, view: Guid) -> Vec<(Guid, P2)> {
    let own = m.elements.id(view);
    let opens = |id: Id| match m.elements.get(id) {
        Some(Element::DetailView(v)) if v.target.map_or(own == Some(id), |t| t == view) && m.plan_level(v.parent).is_some() => {
            callout_extent(m, id, v).into_iter().map(|p| (v.parent, p)).collect::<Vec<_>>()
        }
        _ => Vec::new(),
    };
    m.lookup().referrers(&view).chain(own).flat_map(opens).collect()
}

/// Where the ray from the middle of `region` through `from` meets its boundary, mm. A mark outside the fragment draws
/// its leader to the near side; one inside, to the side beyond it.
pub fn detail_boundary_point([lo, hi]: [P2; 2], from: P2) -> P2 {
    let c = (lo + hi) * 0.5;
    let mut d = from - c;
    if d.length() <= TOL {
        d = P2(1.0, 0.0);
    }
    let mut near: Option<f64> = None;
    for x in [lo.0, hi.0] {
        let t = (x - c.0) / d.0;
        let y = c.1 + d.1 * t;
        if d.0.abs() > 1e-12 && t > 0.0 && (lo.1 - TOL..=hi.1 + TOL).contains(&y) {
            near = near.map_or(Some(t), |n| Some(n.min(t)));
        }
    }
    for y in [lo.1, hi.1] {
        let t = (y - c.1) / d.1;
        let x = c.0 + d.0 * t;
        if d.1.abs() > 1e-12 && t > 0.0 && (lo.0 - TOL..=hi.0 + TOL).contains(&x) {
            near = near.map_or(Some(t), |n| Some(n.min(t)));
        }
    }
    near.map_or(c, |t| c + d * t)
}

/// An elevation mark's ring, in pixels across from its centre.
const MARK_R: f32 = 9.0;
/// How far an elevation mark's arrow reaches past its ring, in pixels.
const MARK_ARROW: f32 = 7.0;
/// How far an elevation mark's name stands behind its ring, in pixels.
const MARK_NAME_GAP: f32 = 6.0;
/// The room kept clear round an elevation mark's box ([`elevation_mark_box`]), in pixels.
const MARK_CLEAR: f32 = 4.0;

/// Where the text of an elevation mark of type `t` stands, its centre at pixel `c` and looking (`lx`, `ly`): behind it.
fn mark_text_at(t: &crate::headings::ElevationType, text: &str, c: (f32, f32), (lx, ly): (f32, f32), offset: [f64; 2]) -> (f32, f32) {
    let (ox, oy) = label_offset_base(offset);
    let back = MARK_R + MARK_NAME_GAP + font::width(text, t.text_size as f32) / 2.0 * lx.abs() + MARK_NAME_GAP * ly.abs();
    (c.0 - lx * back + t.heading.text_offset[0] as f32 + ox, c.1 - ly * back + t.heading.text_offset[1] as f32 + oy)
}

/// The box an elevation mark takes in pixels (`[left, top, right, bottom]`), its ring, its arrow and its text, `k` times as
/// big as annotation is, a gap round it: what [`elevation_mark`] draws.
// shortcut: a mark drawn by an annotation family is taken to be the built-in mark's size; measure the family's own if names
// start running into one.
pub(crate) fn elevation_mark_box(view: &View, m: &Model, v: &Section, k: f32) -> [f32; 4] {
    let c = view.px(crate::elevation::mark(v));
    let (t, text) = (m.elevation_type(v), m.elevation_heading_text(v));
    let at = mark_text_at(&t, &text, c, looking_px(view, v), v.label_offset);
    let (w, h) = (font::width(&text, t.text_size as f32), t.text_size as f32);
    let reach = MARK_R + MARK_ARROW;
    let grown = |from: f32, to: f32| from + (to - from) * k;
    [
        grown(c.0, (c.0 - reach).min(at.0 - w / 2.0)) - MARK_CLEAR,
        grown(c.1, (c.1 - reach).min(at.1 - h / 2.0)) - MARK_CLEAR,
        grown(c.0, (c.0 + reach).max(at.0 + w / 2.0)) + MARK_CLEAR,
        grown(c.1, (c.1 + reach).max(at.1 + h / 2.0)) + MARK_CLEAR,
    ]
}

/// An elevation's marker in plan, where its mark stands (its line's middle unless it was moved apart): a circle with a flag pointing the way it
/// looks, and its label behind it. Its type says which mark and what text.
fn elevation_mark(d: &mut Drawing, m: &Model, v: &Section, view: Option<Guid>) {
    const R: f32 = MARK_R;
    let t = m.elevation_type(v);
    let c = d.view.px(crate::elevation::mark(v));
    let text = m.elevation_heading_text(v);
    if t.marker == crate::headings::ElevationMarker::AnnotationFamily && t.heading.family.is_some() {
        let owner = elevation_values(m, v, view);
        let line = v.end - v.start;
        let angle = line.1.atan2(line.0).to_degrees();
        let shift = label_offset_model(&d.view, d.k, v.label_offset);
        if heading_family(d, m, &t.heading, &owner, &text, crate::elevation::mark(v) + shift, angle, view, false) {
            return;
        }
    }
    let from = d.prims.len();
    let (lx, ly) = looking_px(&d.view, v);
    match t.marker {
        crate::headings::ElevationMarker::CircleFlag | crate::headings::ElevationMarker::AnnotationFamily => {
            let ring: Vec<(f32, f32)> = (0..32)
                .map(|i| {
                    let t = f64::from(i) * PI / 16.0;
                    (c.0 + R * t.cos() as f32, c.1 + R * t.sin() as f32)
                })
                .collect();
            d.push(Prim::Fill { rings: vec![ring.clone()], color: PAPER });
            d.stroke(ring, Pen::BUBBLE, INK, None, true);
            let side = (-ly * R * 0.8, lx * R * 0.8);
            let tip = R + MARK_ARROW;
            let flag = vec![(c.0 + side.0, c.1 + side.1), (c.0 + lx * tip, c.1 + ly * tip), (c.0 - side.0, c.1 - side.1)];
            d.push(Prim::Fill { rings: vec![flag], color: INK });
        }
        crate::headings::ElevationMarker::Arrow => {
            let side = (-ly * R * 0.6, lx * R * 0.6);
            let tip = R + MARK_ARROW;
            let arrow = vec![(c.0 + lx * tip, c.1 + ly * tip), (c.0 + side.0, c.1 + side.1), (c.0 - side.0, c.1 - side.1)];
            d.push(Prim::Fill { rings: vec![arrow], color: INK });
        }
        crate::headings::ElevationMarker::None => {}
    }
    let ink = Rgb(t.text_color[0], t.text_color[1], t.text_color[2]);
    d.text(&text, mark_text_at(&t, &text, c, (lx, ly), v.label_offset), t.text_size as f32, ink);
    d.grow(from, c);
}

/// The type grid `g` draws in. A file that names a type it no longer has (a broken file, which `check` wouldn't pass) draws
/// in the project's default.
fn grid_type(m: &Model, g: &Grid) -> crate::grids::GridType {
    m.grid_types
        .get(&g.type_name)
        .or_else(|| crate::grids::default_type(&m.grid_types, m.language).and_then(|n| m.grid_types.get(n)))
        .cloned()
        .unwrap_or_default()
}

/// The radius of the bubble round a grid's name laid out as `layout`, mm of paper: big enough for the name, and never smaller
/// than a quarter of a millimetre across, as a ring round nothing reads as a dot on the end of the line.
fn grid_bubble(t: &crate::grids::GridType, layout: &crate::text::Layout) -> f64 {
    (0.6 * t.text_size + layout.width.max(layout.height) / 2.0).max(2.2)
}

/// What a plan draws at an end of a grid's line, for a front end's control there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridMark {
    /// Whether the view shows its head there.
    pub on: bool,
    /// Where the line ends, px, and the way out of it, a pixel long.
    pub at: (f32, f32),
    pub out: (f32, f32),
    /// How far its head reaches past the end, px; 0 without one.
    pub past: f32,
}

/// The start and the end of grid `id`'s line as plan `key` draws it through `view`. None for what isn't a grid, one the plan
/// doesn't show, and one whose type draws no head.
pub fn grid_marks(m: &Model, key: impl Key, id: Id, view: &View) -> Option<[GridMark; 2]> {
    let Some(Element::Grid(g)) = m.elements.get(id) else { return None };
    let (look, t) = (Look::of(m, key), grid_type(m, g));
    if t.symbol == crate::grids::GridSymbol::None || !look.shows(id) {
        return None;
    }
    let (start, end) = Crop::of(m, key).map_or(Some((g.start, g.end)), |c| c.clip(g.start, g.end))?;
    let (a, b) = (view.px(start), view.px(end));
    let len = (b.0 - a.0).hypot(b.1 - a.1).max(1e-3);
    let out = ((b.0 - a.0) / len, (b.1 - a.1) / len);
    // An annotation family's head is as long as it is: its control stands where the end of a bubble would be.
    let head = 2.0 * grid_bubble(&t, &crate::text::layout(&t.text_type(), &g.name, &[]));
    let past = head as f32 * sheet::DENSITY as f32 * annotation(m, key, *view);
    let mark = |on: bool, at, out| GridMark { on, at, out, past: if on { past } else { 0.0 } };
    let [first, last] = look.grid_heads(id);
    Some([mark(first, a, (-out.0, -out.1)), mark(last, b, out)])
}

/// A grid line drawn in its type's pattern, pen and colour, with a bubble holding its name beyond its start and its end, each
/// where `heads` says the view shows it.
fn grid(d: &mut Drawing, m: &Model, g: &Grid, (start, end): (P2, P2), heads: [bool; 2], view: Option<Guid>) {
    let t = grid_type(m, g);
    let color = Rgb(t.color[0], t.color[1], t.color[2]);
    // Pixels to a mm of paper: the pattern's and the bubble's lengths are paper mm, as a detail line's are.
    let px_per_mm = sheet::DENSITY as f32 * d.paper;
    let (a, b) = (d.view.px(start), d.view.px(end));
    let dash = t.line_pattern.as_ref().and_then(|n| m.line_patterns.get(n)).and_then(|p| grid_dash(p, px_per_mm));
    d.stroke(vec![a, b], t.line_pen, color, dash, false);
    let len = (b.0 - a.0).hypot(b.1 - a.1).max(1e-3);
    let dir = ((b.0 - a.0) / len, (b.1 - a.1) / len);
    let layout = crate::text::layout(&t.text_type(), &g.name, &[]);
    let r = grid_bubble(&t, &layout) as f32 * px_per_mm;
    // Whether an end is done: its family drawn, or none asked for.
    let mut done = heads.map(|on| !on);
    if t.symbol == crate::grids::GridSymbol::AnnotationFamily {
        let scale = view.map_or_else(|| "1:100".to_string(), |id| format!("1:{}", scale_of(m, id)));
        let owner = BTreeMap::from([("name", g.name.clone()), ("type", g.type_name.clone()), ("scale", scale)]);
        let angle = (end - start).1.atan2((end - start).0).to_degrees();
        for (done, at) in done.iter_mut().zip([start, end]) {
            *done = *done || heading_family(d, m, &t.heading, &owner, &g.name, at, angle, view, false);
        }
    }
    if t.symbol == crate::grids::GridSymbol::None {
        return;
    }
    for (((x, y), k), done) in [(a, -1.0f32), (b, 1.0f32)].into_iter().zip(done) {
        if done {
            continue;
        }
        let c = (x + dir.0 * r * k, y + dir.1 * r * k);
        let ring = (0..32).map(|i| {
            let th = i as f32 * (PI as f32) / 16.0;
            (c.0 + r * th.cos(), c.1 + r * th.sin())
        });
        d.stroke(ring.collect(), t.line_pen, color, None, true);
        // Its name, centred in the bubble: mm of paper, as a note's lettering is.
        let frame = NoteFrame {
            at: (c.0 - layout.width as f32 / 2.0 * px_per_mm, c.1 - layout.height as f32 / 2.0 * px_per_mm),
            k: px_per_mm,
            angle: 0.0,
        };
        lettering_fallback(d, &layout, frame, color);
    }
}

/// Site's three origins where `shows` says a view shows them, and `inside` its crop: the Internal Origin as two arrows along
/// the project's x and y, the Project Base Point as a circle with a cross in it, the Survey Point as a circle with a
/// triangle in it, as Revit draws them. Annotation-sized, and no element's, so never picked.
pub(crate) fn origin_marks(d: &mut Drawing, m: &Model, shows: impl Fn(&str) -> bool, to: impl Fn([f64; 3]) -> Option<P2>) {
    const R: f32 = 9.0;
    const BLUE: Rgb = Rgb(40, 80, 170);
    let ring = |c: (f32, f32)| -> Vec<(f32, f32)> {
        (0..40)
            .map(|i| {
                let t = f64::from(i) * PI / 20.0;
                (c.0 + R * t.cos() as f32, c.1 + R * t.sin() as f32)
            })
            .collect()
    };
    let co = &m.coordinates;
    use crate::coordinates::Point;
    d.owner = Point::Internal.id(m);
    if shows("internalorigin")
        && let Some(at) = to([0.0; 3])
    {
        let (x, y) = d.view.px(at);
        let from = d.prims.len();
        for (ink, (dx, dy)) in [(Rgb(200, 40, 40), (1.0, 0.0)), (Rgb(30, 150, 60), (0.0, -1.0))] {
            let tip = (x + dx * 24.0, y + dy * 24.0);
            d.stroke(vec![(x, y), tip], Pen::PROJECTION, ink, None, false);
            let (px, py) = (-dy, dx);
            let head = vec![
                (tip.0 - dx * 6.0 + px * 3.5, tip.1 - dy * 6.0 + py * 3.5),
                tip,
                (tip.0 - dx * 6.0 - px * 3.5, tip.1 - dy * 6.0 - py * 3.5),
            ];
            d.stroke(head, Pen::PROJECTION, ink, None, false);
        }
        d.grow(from, (x, y));
        d.on_top.extend(d.owner);
    }
    d.owner = Point::Base.id(m);
    if shows("projectbasepoint")
        && let Some(at) = to(co.base)
    {
        let c = d.view.px(at);
        let from = d.prims.len();
        d.stroke(ring(c), Pen::PROJECTION, BLUE, None, true);
        let k = R * std::f32::consts::FRAC_1_SQRT_2;
        d.stroke(vec![(c.0 - k, c.1 - k), (c.0 + k, c.1 + k)], Pen::PROJECTION, BLUE, None, false);
        d.stroke(vec![(c.0 - k, c.1 + k), (c.0 + k, c.1 - k)], Pen::PROJECTION, BLUE, None, false);
        d.grow(from, c);
        d.on_top.extend(d.owner);
    }
    d.owner = Point::Survey.id(m);
    if shows("surveypoint")
        && let Some(at) = to(co.survey)
    {
        let c = d.view.px(at);
        let from = d.prims.len();
        d.stroke(ring(c), Pen::PROJECTION, BLUE, None, true);
        let h = R * 0.8;
        d.stroke(vec![(c.0, c.1 - h), (c.0 + h * 0.87, c.1 + h * 0.5), (c.0 - h * 0.87, c.1 + h * 0.5)], Pen::PROJECTION, BLUE, None, true);
        d.grow(from, c);
        d.on_top.extend(d.owner);
    }
    d.owner = None;
}

/// The on and off lengths of a grid's line pattern in pixels, no segment shorter than 2 px: a dot is 0.01 mm on paper, a
/// fraction of a pixel that a canvas kept between frames loses while a view moves, so the dot of a chain would go.
fn grid_dash(pattern: &crate::lines::LinePattern, px_per_mm: f32) -> Option<Vec<f32>> {
    pattern.dash(px_per_mm).map(|dash| dash.into_iter().map(|x| x.max(2.0)).collect())
}

/// A camera's symbol in plan, at its eye: a little body pointing the way it looks, a line to what it looks at, and its name
/// behind it. Drawn as a section's or an elevation's mark is (the symbol grows with the view's annotation).
fn camera_mark(d: &mut Drawing, v: &View3D) {
    let Some(cam) = v.camera else { return };
    let a = d.view.px(P2(cam.eye[0], cam.eye[1]));
    let b = d.view.px(P2(cam.target[0], cam.target[1]));
    // The line to what it looks at, dashed, at the model's size.
    let dash = d.dash(&[12.0, 6.0]);
    d.stroke(vec![a, b], Pen::PROJECTION, INK, dash, false);
    // The symbol, drawn at its own size then grown as the view's annotation is.
    let len = (b.0 - a.0).hypot(b.1 - a.1).max(1e-3);
    let (ux, uy) = ((b.0 - a.0) / len, (b.1 - a.1) / len);
    let (px, py) = (-uy, ux);
    let from = d.prims.len();
    // The body: a small box square to the line, centred a little behind the eye.
    let (back, half, depth) = (-7.0f32, 9.0f32, 8.0f32);
    let c = (a.0 + ux * back, a.1 + uy * back);
    let body = vec![
        (c.0 - ux * depth + px * half, c.1 - uy * depth + py * half),
        (c.0 + ux * depth + px * half, c.1 + uy * depth + py * half),
        (c.0 + ux * depth - px * half, c.1 + uy * depth - py * half),
        (c.0 - ux * depth - px * half, c.1 - uy * depth - py * half),
    ];
    d.push(Prim::Fill { rings: vec![body.clone()], color: PAPER });
    d.stroke(body, Pen::BUBBLE, INK, None, true);
    // The lens: a small dark circle at the front, toward the target.
    let lc = (c.0 + ux * (depth + 3.0), c.1 + uy * (depth + 3.0));
    let ring: Vec<(f32, f32)> = (0..16)
        .map(|i| (lc.0 + 3.5 * (f64::from(i) * PI / 8.0).cos() as f32, lc.1 + 3.5 * (f64::from(i) * PI / 8.0).sin() as f32))
        .collect();
    d.push(Prim::Fill { rings: vec![ring], color: INK });
    // Its name behind the eye, against the way it looks.
    let name_at = (a.0 - ux * (14.0 + font::width(&v.name, 10.0) / 2.0), a.1 - uy * (14.0 + font::width(&v.name, 10.0) / 2.0));
    d.text(&v.name, name_at, 10.0, INK);
    d.grow(from, a);
}

/// The eye of the nearest camera whose mark (body, lens or name) the cursor at pixel `at` is over, so that a click on
/// the mark lands on the camera's eye, never on a corner of its symbol. None off a camera's mark, and for a camera the
/// plan `level` hides (Cameras, or the camera itself), which it doesn't draw. The body, lens and name sizes are those
/// `render::camera_mark` draws with.
pub fn camera_at(m: &Model, level: Id, v: &View, at: (f32, f32)) -> Option<(Id, P2)> {
    let (x, y) = at;
    let plan = m.plan_level(level).unwrap_or(level);
    // What the plan hides, asked only once the cursor is over a mark: the snap asks this at every frame.
    let look = std::cell::OnceCell::new();
    let shown = |id: Id| look.get_or_init(|| Look::of(m, level)).shows(id);
    // The 3D views from the lookup, rather than every element: the snap asks this at every frame of a tool drawing.
    m.lookup()
        .rare("view3d")
        .filter_map(|id| Some((id, m.elements.get(id)?)))
        .filter_map(|(id, e)| {
            let Element::View3D(view) = e else { return None };
            let c = view.camera?;
            if m.camera_level(c.eye[2]) != Some(plan) {
                return None;
            }
            let eye = P2(c.eye[0], c.eye[1]);
            let target = P2(c.target[0], c.target[1]);
            let a = v.px(eye);
            let b = v.px(target);
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let len = (dx * dx + dy * dy).sqrt();
            let (ux, uy) = if len > 1e-6 { (dx / len, dy / len) } else { (1.0, 0.0) };
            let (px, py) = (-uy, ux);
            let (back, half, depth) = (-7.0, 9.0, 8.0);
            let c = (a.0 + ux * back, a.1 + uy * back);
            let body = [
                (c.0 - ux * depth + px * half, c.1 - uy * depth + py * half),
                (c.0 + ux * depth + px * half, c.1 + uy * depth + py * half),
                (c.0 + ux * depth - px * half, c.1 + uy * depth - py * half),
                (c.0 - ux * depth - px * half, c.1 - uy * depth - py * half),
            ];
            let lens = (c.0 + ux * (depth + 3.0), c.1 + uy * (depth + 3.0));
            let w = font::width(&view.name, 10.0);
            let name = (a.0 - ux * (14.0 + w / 2.0), a.1 - uy * (14.0 + w / 2.0));
            let on_body = inside_polygon((x, y), &body);
            let on_lens = (x - lens.0).powi(2) + (y - lens.1).powi(2) <= 5.5f32.powi(2);
            let on_name = (x - name.0).abs() <= w / 2.0 + 2.0 && (y - name.1).abs() <= 7.0;
            (on_body || on_lens || on_name).then_some(((x - a.0).powi(2) + (y - a.1).powi(2), id, eye))
        })
        .filter(|(_, id, _)| shown(*id))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, id, eye)| (id, eye))
}

/// A part of a camera mark a plan's Modify tool can drag: the eye's grip, the target's grip, or the line between them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraPart {
    Eye,
    Target,
    Line,
}

/// How near a press must be to a camera's eye or target grip, pixels.
pub const CAMERA_NODE_REACH: f32 = 8.0;
/// How near a press must be to the line between eye and target, pixels.
pub const CAMERA_LINE_REACH: f32 = 5.0;

/// The visible camera part under a canvas pixel `at` of plan `view`, for the Modify tool: the nearest node within
/// its reach first, then the nearest line within its reach. Hidden cameras (by the plan's Look, as `camera_at`
/// asks) and cameras on another level are left out. Ties are deterministic (nearest, then lower id; target before eye).
pub fn camera_part_at(m: &Model, view: Id, v: &View, at: (f32, f32)) -> Option<(Id, CameraPart)> {
    if !at.0.is_finite() || !at.1.is_finite() || !v.scale.is_finite() || v.scale <= 0.0 || !v.cx.is_finite() || !v.cy.is_finite() {
        return None;
    }
    let plan = m.plan_level(view).unwrap_or(view);
    // What the plan hides, asked only once the cursor is over a visible camera's zone.
    let look = std::cell::OnceCell::new();
    let shown = |id: Id| look.get_or_init(|| Look::of(m, view)).shows(id);
    let mut node: Option<(f32, Id, CameraPart)> = None;
    let mut line: Option<(f32, Id)> = None;
    let dist = |a: (f32, f32), b: (f32, f32)| ((a.0 - b.0) * (a.0 - b.0) + (a.1 - b.1) * (a.1 - b.1)).sqrt();
    for id in m.lookup().rare("view3d") {
        let Some(Element::View3D(view3d)) = m.elements.get(id) else { continue };
        let Some(c) = view3d.camera else { continue };
        if m.camera_level(c.eye[2]) != Some(plan) || !shown(id) {
            continue;
        }
        let a = v.px(P2(c.eye[0], c.eye[1]));
        let b = v.px(P2(c.target[0], c.target[1]));
        if !a.0.is_finite() || !a.1.is_finite() || !b.0.is_finite() || !b.1.is_finite() {
            continue;
        }
        // Target before eye, so a tie between coincident grips keeps the target.
        for (part, q) in [(CameraPart::Target, b), (CameraPart::Eye, a)] {
            let d = dist(at, q);
            if d <= CAMERA_NODE_REACH {
                let better = match node {
                    None => true,
                    Some((bd, bid, bpart)) => {
                        d < bd || (d == bd && (id < bid || (id == bid && part == CameraPart::Target && bpart == CameraPart::Eye)))
                    }
                };
                if better {
                    node = Some((d, id, part));
                }
            }
        }
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len2 = dx * dx + dy * dy;
        if len2 > 1e-12 {
            let t = (((at.0 - a.0) * dx + (at.1 - a.1) * dy) / len2).clamp(0.0, 1.0);
            if t > 0.0 && t < 1.0 {
                let p = (a.0 + t * dx, a.1 + t * dy);
                let d = dist(at, p);
                if d <= CAMERA_LINE_REACH {
                    let better = match line {
                        None => true,
                        Some((bd, bid)) => d < bd || (d == bd && id < bid),
                    };
                    if better {
                        line = Some((d, id));
                    }
                }
            }
        }
    }
    if let Some((_, id, part)) = node {
        return Some((id, part));
    }
    line.map(|(_, id)| (id, CameraPart::Line))
}

/// Whether `p` lies inside `polygon`, by the even-odd rule. A camera's mark is a turned box, so its corners are not
/// axis-aligned.
fn inside_polygon(p: (f32, f32), polygon: &[(f32, f32)]) -> bool {
    let mut inside = false;
    let mut j = polygon.len().saturating_sub(1);
    for i in 0..polygon.len() {
        let (xi, yi) = polygon[i];
        let (xj, yj) = polygon[j];
        if (yi > p.1) != (yj > p.1) && p.0 < (xj - xi) * (p.1 - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn hex(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2)
}

/// A dash's lengths, a space between each: as SVG's `stroke-dasharray` and PDF's `d` take them.
pub(crate) fn spaced(dash: &[f32]) -> String {
    dash.iter().map(f32::to_string).collect::<Vec<_>>().join(" ")
}

/// SVG path data for a polyline or ring.
fn path_data(pts: &[(f32, f32)], closed: bool) -> String {
    let mut s = String::new();
    for (i, (x, y)) in pts.iter().enumerate() {
        let _ = write!(s, "{}{x:.1} {y:.1}", if i == 0 { "M" } else { " L" });
    }
    if closed {
        s.push_str(" Z");
    }
    s
}

pub fn svg(d: &Drawing) -> String {
    svg_of(d, |_| None)
}

/// [`svg`], its shapes in groups that say what they draw: `of` tells the category and the id of the element primitive `i` is of.
/// Shapes that follow each other and are of one element share a group, so the order they paint in stays; one of no element
/// is in none.
pub(crate) fn svg_of<'a>(d: &Drawing, of: impl Fn(usize) -> Option<(&'a str, Id)>) -> String {
    let (w, h) = (d.view.width, d.view.height);
    let mut s = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}"><rect width="{w}" height="{h}" fill="{}"/>"#,
        hex(PAPER)
    );
    let mut group = None;
    for (i, p) in d.paint_prims() {
        if matches!(p, Prim::Text { .. }) {
            continue;
        }
        let element = of(i);
        if element != group {
            if group.is_some() {
                s.push_str("</g>");
            }
            if let Some((category, id)) = element {
                let _ = write!(s, r#"<g data-category="{category}" data-id="{id}">"#);
            }
            group = element;
        }
        let _ = match p {
            Prim::Text { .. } => continue,
            Prim::Fill { rings, color } => {
                let data: Vec<String> = rings.iter().map(|r| path_data(r, true)).collect();
                let opacity = match d.alpha(i) {
                    255 => String::new(),
                    a => format!(r#" fill-opacity="{:.3}""#, f64::from(a) / 255.0),
                };
                write!(s, r#"<path d="{}" fill="{}"{opacity}/>"#, data.join(" "), hex(*color))
            }
            Prim::Line { pts, width, color, dash, closed } => {
                let dash = dash.as_ref().map_or_else(String::new, |d| format!(r#" stroke-dasharray="{}""#, spaced(d)));
                let cap = d.cap(i);
                let linecap = match cap {
                    crate::lines::LineCap::Round => "round",
                    crate::lines::LineCap::Square => "square",
                    crate::lines::LineCap::Butt | crate::lines::LineCap::Diamond => "butt",
                };
                // A hairline (pen 0) is one pixel of whatever shows the SVG, at any zoom.
                let width_attr = if *width > 0.0 { format!(r#"{width}""#) } else { r#"1" vector-effect="non-scaling-stroke""#.to_string() };
                let color_hex = hex(*color);
                let res = write!(
                    s,
                    r#"<path d="{}" fill="none" stroke="{color_hex}" stroke-width="{width_attr} stroke-linecap="{linecap}" stroke-linejoin="{}"{dash}/>"#,
                    path_data(pts, *closed),
                    if d.mitred(i) { "miter" } else { "round" }
                );
                if cap == crate::lines::LineCap::Diamond {
                    for diamond in diamond_caps(pts, *width, *closed) {
                        let _ = write!(s, r#"<path d="{}" fill="{color_hex}"/>"#, path_data(&diamond, true));
                    }
                }
                res
            }
            Prim::Image { at, width, height, rgba, angle, full, .. } => {
                match image_pixels(*width, *height, &Prim::pixels(*width, *height, rgba, full)).and_then(|pm| pm.encode_png().ok()) {
                    Some(png) => {
                        let turn = if angle.is_finite() && *angle != 0.0 {
                            format!(
                                r#" transform="rotate({} {} {})""#,
                                angle.to_degrees(),
                                at.0 + *width as f32 / 2.0,
                                at.1 + *height as f32 / 2.0
                            )
                        } else {
                            String::new()
                        };
                        write!(
                            s,
                            r#"<image x="{}" y="{}" width="{width}" height="{height}"{turn} href="data:image/png;base64,{}"/>"#,
                            at.0,
                            at.1,
                            crate::commands::base64(&png)
                        )
                    }
                    None => Ok(()),
                }
            }
        };
    }
    if group.is_some() {
        s.push_str("</g>");
    }
    s.push_str("</svg>\n");
    s
}

fn path(rings: &[&[(f32, f32)]], closed: bool) -> Option<tiny_skia::Path> {
    let mut pb = PathBuilder::new();
    for ring in rings {
        for (i, &(x, y)) in ring.iter().enumerate() {
            if i == 0 { pb.move_to(x, y) } else { pb.line_to(x, y) }
        }
        if closed {
            pb.close();
        }
    }
    pb.finish()
}

/// `d`'s pixels, row by row as red, green, blue and alpha, drawn on paper or over `under` (a section's picture at its size):
/// what a front end shows as a texture.
pub fn rgba(d: &Drawing, under: Option<&view3d::Image>) -> Result<Vec<u8>, String> {
    let mut pm = match under.filter(|i| i.width == d.view.width && i.height == d.view.height) {
        Some(i) => picture(i.width, i.height, &i.rgba).ok_or("the image size is out of range")?,
        None => {
            let mut pm = Pixmap::new(d.view.width, d.view.height).ok_or("the image size is out of range")?;
            pm.fill(Color::from_rgba8(PAPER.0, PAPER.1, PAPER.2, 255));
            pm
        }
    };
    paint(&mut pm, d, Transform::identity(), None);
    Ok(pm.take())
}

/// A family's floor plan (F4) overlays each component's projection and cut outlines on the plan of `level`.
/// With a View Range, `seen` gives its lowest and highest visible heights. Each drawn piece and its strokes retain
/// their form and nested instance identity for point, edge and box selection.
pub(crate) fn family_plan(m: &Model, level: Id, view: View, seen: Option<(f64, f64)>) -> (Drawing, DisplayedForms) {
    let mut picks = DisplayedForms::default();
    let window = near_box(&view);
    // One cache for the project's plan and its own pass over the components: each built once.
    let mut shapes = PlanShapes::new(m, &view);
    let key = m.guid(level);
    let (k, n) = (annotation(m, level, view), scale_of(m, level));
    let raw = plan_raw_with_shapes(m, key, view, false, k, n, true, None, None, window, &mut shapes, Some(&mut picks), false);
    let mut d = plan_finish(m, key, false, false, raw.d, &raw.underlay);
    let cut = m.level(level).map_or(crate::model::CUT_HEIGHT, |l| l.view_range.cut);
    let look = Look::of(m, level);
    let mut extra = Drawing::new(view);
    (extra.k, extra.paper, extra.detail, extra.weights) = (d.k, d.paper, d.detail, d.weights);
    let query = component_index::Query {
        window,
        heights: Some(seen.map_or([f64::NEG_INFINITY, f64::INFINITY], |(lo, hi)| [lo, hi])),
        level: None,
        cut: None,
    };
    let candidates = component_index::candidates(m, query);
    let placed = || {
        candidates.iter().filter_map(|(&id, p)| match m.elements.get(id) {
            Some(Element::Component(c)) if look.shows(id) => Some((id, p, c)),
            _ => None,
        })
    };
    shapes.prepare(placed().map(|(_, p, c)| (p, c)));
    for (id, candidate, c) in placed() {
        let (_, mut pieces) = shapes.pieces(candidate, c, window, true);
        pieces.retain(|p| {
            plan_draws(p, d.detail, cut)
                && seen.is_none_or(|(lo, hi)| p.top > lo && p.bottom < hi)
                && p.sub.is_none_or(|k| look.shows_sub(k))
        });
        extra.owner = Some(id);
        extra.part(Part::Projection);
        let mut strokes = vec![Vec::new(); pieces.len()];
        component(&mut extra, m, &pieces, false, |i, a, b| strokes[i].push((a, b)));
        extra.part(Part::Cut);
        for (p, mut strokes) in pieces.into_iter().zip(strokes) {
            if p.bottom < cut && p.top > cut {
                // A form drawn in a subcategory is cut in that subcategory's cut pen; the rest in the cut pen.
                extra.sub(p.sub);
                let pen = if p.sub.is_some() { BY_CATEGORY } else { Pen::CUT };
                // Its outlines, never the pieces of a region with a hole (a ring's cut is two circles).
                for ring in crate::family::views::plan_cut_outlines(&p.tris, cut) {
                    extra.line(&ring, pen, INK, true);
                    strokes.extend(geom::ring_edges(&ring));
                }
            }
            picks.push_plan(p, strokes);
        }
        extra.sub(None);
    }
    extra.owner = None;
    extra.part(Part::Projection);
    extra.by_category(&m.line_patterns, |o, sub| style_of(m, o, sub));
    system_colours(&mut extra, m);
    look.dress(&mut extra);
    extra.weigh(|o| annotates(m, o));
    let subs = extra.take_subs();
    let caps = extra.take_caps();
    for (((((prim, owner), part), pen), sub), cap) in
        extra.prims.into_iter().zip(extra.owners).zip(extra.parts).zip(extra.pens).zip(subs).zip(caps)
    {
        d.subs.resize(d.prims.len(), None);
        d.subs.push(sub);
        if cap != crate::lines::LineCap::Round || !d.caps.is_empty() {
            d.caps.resize(d.prims.len(), crate::lines::LineCap::Round);
            d.caps.push(cap);
        }
        d.prims.push(prim);
        d.owners.push(owner);
        d.parts.push(part);
        d.pens.push(pen);
    }
    (d, picks)
}

/// A picture of `width` x `height` premultiplied RGBA pixels as a PNG: what a front end's screenshot is written as.
pub fn rgba_png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    if rgba.len() as u64 != u64::from(width) * u64::from(height) * 4 {
        return Err(format!("{} bytes aren't a picture of {width} x {height}", rgba.len()));
    }
    picture(width, height, rgba).ok_or("the image size is out of range")?.encode_png().map_err(|e| e.to_string())
}

pub fn png(d: &Drawing) -> Result<Vec<u8>, String> {
    held_to_memory(d.view.width, d.view.height)?;
    let mut pm = Pixmap::new(d.view.width, d.view.height).ok_or("the image size is out of range")?;
    pm.fill(Color::from_rgba8(PAPER.0, PAPER.1, PAPER.2, 255));
    paint(&mut pm, d, Transform::identity(), None);
    pm.encode_png().map_err(|e| e.to_string())
}

/// The most pixels [`png_within`] makes of a view as large as its scale makes it: a page of 8,000 by 8,000.
pub const MAX_VIEW_PIXELS: u64 = 64_000_000;
/// The longest side [`png_within`] makes, px: past it few programs open a picture.
pub const MAX_VIEW_SIDE: u32 = 32_767;

/// `d` as a PNG and its size: its own size, or smaller, whole, to be no wider than `width`, no taller than `height`, and within
/// [`MAX_VIEW_SIDE`] and [`MAX_VIEW_PIXELS`].
pub fn png_within(d: &Drawing, width: Option<u32>, height: Option<u32>) -> Result<(Vec<u8>, [u32; 2]), String> {
    let (w, h) = (f64::from(d.view.width.max(1)), f64::from(d.view.height.max(1)));
    let within = |most: Option<u32>, side: f64| f64::from(most.unwrap_or(MAX_VIEW_SIDE).clamp(1, MAX_VIEW_SIDE)) / side;
    let k = 1f64.min(within(width, w)).min(within(height, h)).min((MAX_VIEW_PIXELS as f64 / (w * h)).sqrt());
    if k >= 1.0 {
        return Ok((png(d)?, [d.view.width, d.view.height]));
    }
    // What is asked for exactly is not lost to rounding.
    let side = |n: f64| ((n * k + 1e-6).floor() as u32).max(1);
    let (width, height) = (side(w), side(h));
    let rgba = raster(d, width, height, k as f32, (0.0, 0.0), None)?;
    let pm = IntSize::from_wh(width, height).and_then(|size| Pixmap::from_vec(rgba, size)).ok_or("the image size is out of range")?;
    Ok((pm.encode_png().map_err(|e| e.to_string())?, [width, height]))
}

/// The most pixels [`raster`] makes: a page at 1200 dpi on A0 is about 700 million, too many for memory; this is A1 at 600.
pub const MAX_RASTER_PIXELS: u64 = 300_000_000;

/// Refuses a picture of more than [`MAX_RASTER_PIXELS`]: running out of memory is a crash nothing catches.
fn held_to_memory(width: u32, height: u32) -> Result<(), String> {
    if u64::from(width) * u64::from(height) > MAX_RASTER_PIXELS {
        return Err(format!("a picture {width} × {height} px is too large to make; lower its resolution"));
    }
    Ok(())
}

/// `d` painted on white paper `width` × `height` px, each of its pixels `k` of the paper's and the drawing's origin at `(x, y)`
/// of it, painted only inside `clip` (left, top, width, height, px) when there is one: its pixels as RGBA, row by row, every
/// one opaque. What a page printed from a drawing at a scale is made of.
pub fn raster(d: &Drawing, width: u32, height: u32, k: f32, (x, y): (f32, f32), clip: Option<[f32; 4]>) -> Result<Vec<u8>, String> {
    held_to_memory(width, height)?;
    if !(k.is_finite() && k > 0.0 && x.is_finite() && y.is_finite()) {
        return Err("the drawing's place on the picture is not a number".to_string());
    }
    let mut pm = Pixmap::new(width, height).ok_or("the image size is out of range")?;
    pm.fill(Color::from_rgba8(PAPER.0, PAPER.1, PAPER.2, 255));
    let mask = match clip {
        Some([l, t, w, h]) => {
            let mut mask = tiny_skia::Mask::new(width, height).ok_or("the image size is out of range")?;
            let rect = tiny_skia::Rect::from_xywh(l, t, w, h).ok_or("the printable area is empty")?;
            mask.fill_path(&PathBuilder::from_rect(rect), FillRule::Winding, false, Transform::identity());
            Some(mask)
        }
        None => None,
    };
    paint(&mut pm, d, Transform::from_row(k, 0.0, 0.0, k, x, y), mask.as_ref());
    Ok(pm.take())
}

/// A picture's pixels as a pixmap.
fn picture(width: u32, height: u32, rgba: &[u8]) -> Option<Pixmap> {
    Pixmap::from_vec(rgba.to_vec(), IntSize::from_wh(width, height)?)
}

/// [`picture`] of an image's own pixels, straight RGBA ([`Prim::pixels`]): a pixmap's are premultiplied.
fn image_pixels(width: u32, height: u32, rgba: &[u8]) -> Option<Pixmap> {
    let mut pm = picture(width, height, rgba)?;
    for [r, g, b, a] in pm.data_mut().as_chunks_mut::<4>().0 {
        if *a < 255 {
            for c in [r, g, b] {
                *c = (u16::from(*c) * u16::from(*a) / 255) as u8;
            }
        }
    }
    Some(pm)
}

/// Paint a saved 3D view's revision marks into its PNG, using the picture that provided the visible model pixels.
pub(crate) fn paint_element_clouds_3d(m: &Model, key: Guid, cam: &Camera, section: Option<(view3d::P3, view3d::P3)>, image: &mut Image) {
    if !m.has_element_clouds() {
        return;
    }
    let bounds = image.visible_bounds(&revision_clouds::targets(m, key));
    let scale = crate::dims3d::SCREEN / scale_of(m, key);
    let view = View { width: image.view_width, height: image.view_height, scale, angle: 0.0, cx: 0.0, cy: 0.0 };
    let drawing = element_cloud_overlay(m, key, view, &bounds, cam, section);
    if drawing.prims.is_empty() {
        return;
    }
    let Some(size) =
        IntSize::from_wh(image.width, image.height).filter(|s| s.width() as usize * s.height() as usize * 4 == image.rgba.len())
    else {
        return;
    };
    if let Some(mut pm) = Pixmap::from_vec(std::mem::take(&mut image.rgba), size) {
        let (sx, sy) = (image.width as f32 / view.width as f32, image.height as f32 / view.height as f32);
        paint(&mut pm, &drawing, Transform::from_scale(sx, sy), None);
        image.rgba = pm.take();
    }
}

/// The display list drawn over what `pm` holds.
fn paint(pm: &mut Pixmap, d: &Drawing, t: Transform, clip: Option<&tiny_skia::Mask>) {
    for (i, p) in d.paint_prims() {
        let mut paint = Paint { anti_alias: true, ..Paint::default() };
        match p {
            Prim::Text { .. } => continue,
            Prim::Fill { rings, color } => {
                paint.set_color_rgba8(color.0, color.1, color.2, d.alpha(i));
                let rings: Vec<&[(f32, f32)]> = rings.iter().map(Vec::as_slice).collect();
                if let Some(path) = path(&rings, true) {
                    pm.fill_path(&path, &paint, FillRule::Winding, t, clip);
                }
            }
            Prim::Line { pts, width, color, dash, closed } => {
                paint.set_color_rgba8(color.0, color.1, color.2, 255);
                // A surface's lines over a section's picture lie on its pixels, as the picture's own lines do: each as dark as the
                // next, and none over the edge of what cuts it short.
                let whole = (d.regions.section().is_some() && t.is_identity() && d.parts.get(i) == Some(&Part::Pattern))
                    .then(|| surfaces::on_pixels(pts))
                    .flatten();
                let pts = whole.as_ref().map_or(pts.as_slice(), |l| l.as_slice());
                let cap = d.cap(i);
                let line_cap = match cap {
                    crate::lines::LineCap::Round => LineCap::Round,
                    crate::lines::LineCap::Square => LineCap::Square,
                    crate::lines::LineCap::Butt | crate::lines::LineCap::Diamond => LineCap::Butt,
                };
                let stroke = Stroke {
                    width: *width,
                    line_cap: if whole.is_some() { LineCap::Butt } else { line_cap },
                    line_join: if d.mitred(i) { LineJoin::Miter } else { LineJoin::Round },
                    dash: dash.clone().and_then(|d| StrokeDash::new(d, 0.0)),
                    ..Stroke::default()
                };
                if let Some(path) = path(&[pts], *closed) {
                    pm.stroke_path(&path, &paint, &stroke, t, clip);
                }
                if cap == crate::lines::LineCap::Diamond {
                    for diamond in diamond_caps(pts, *width, *closed) {
                        if let Some(dp) = self::path(&[&diamond], true) {
                            pm.fill_path(&dp, &paint, FillRule::Winding, t, clip);
                        }
                    }
                }
            }
            Prim::Image { at, width, height, rgba, angle, full, .. } => {
                if let Some(img) = image_pixels(*width, *height, &Prim::pixels(*width, *height, rgba, full)) {
                    let turned = angle.is_finite() && *angle != 0.0;
                    // At its own size it lands on whole pixels, as it always has; scaled or turned, it is smoothed.
                    let (x, y, quality) = if t.is_identity() && !turned {
                        (at.0.round() as i32, at.1.round() as i32, tiny_skia::FilterQuality::Nearest)
                    } else {
                        (0, 0, tiny_skia::FilterQuality::Bilinear)
                    };
                    let mut t = if t.is_identity() && !turned { t } else { t.pre_translate(at.0, at.1) };
                    if turned {
                        t = t.pre_rotate_at(angle.to_degrees(), *width as f32 / 2.0, *height as f32 / 2.0);
                    }
                    pm.draw_pixmap(x, y, img.as_ref(), &PixmapPaint { quality, ..PixmapPaint::default() }, t, clip);
                }
            }
        }
    }
}

#[cfg(test)]
mod sweep_tests;

#[cfg(test)]
mod tests {
    #[test]
    fn a_plans_camera_sees_a_point_where_the_plan_draws_it() {
        for angle in [0.0, 30.0, -110.0] {
            let view = super::View { scale: 0.07, cx: 1200.0, cy: -800.0, width: 900, height: 700, angle };
            let cam = super::plan_camera(&view);
            for q in [super::P2(0.0, 0.0), super::P2(5000.0, 300.0), super::P2(-2500.0, 4100.0)] {
                let ((x, y), (u, v, _)) = (view.px(q), cam.project([q.0, q.1, 2400.0]));
                assert!((f64::from(x) - u).abs() < 1e-3 && (f64::from(y) - v).abs() < 1e-3, "{angle}: {x} {y}, {u} {v}");
            }
        }
    }

    use super::*;
    use crate::engine::Session;
    use crate::units::Units;

    #[test]
    fn component_plan_edge_callback_shows_a_lower_form_through_a_project_opening() {
        let mut s = Session::new();
        s.script(
            r#"family {"name":"Two heights","types":{"A":{}},"forms":[{"profile":[[0,0],[1000,0],[1000,600],[0,600]],"from":200,"to":400},{"profile":[[0,250],[1000,250],[1000,350],[0,350]],"from":0,"to":100}]}
family {"name":"Cutter","types":{"A":{}},"options":{"cut_with_voids_when_loaded":true},"forms":[{"void":true,"cuts":"host","profile":[[300,100],[700,100],[700,500],[300,500]],"from":150,"to":450}]}
component {"family":"Two heights","at":[0,0]}
component {"family":"Cutter","at":[0,0]}"#,
        )
        .unwrap();
        let id = |family| {
            s.model.elements.iter().find_map(|(&id, e)| matches!(e, Element::Component(c) if c.family == family).then_some(id)).unwrap()
        };
        let (target, cutter) = (id("Two heights"), id("Cutter"));
        s.execute("cut_geometry", &serde_json::json!({"target": target, "cutter": cutter})).unwrap();
        let Some(Element::Component(c)) = s.model.elements.get(target) else { panic!("expected the cut component") };
        let mut d = Drawing::new(View { cx: 500.0, cy: 300.0, scale: 0.5, width: 800, height: 600, angle: 0.0 });
        d.owner = Some(target);
        let mut strokes = Vec::new();
        component(&mut d, &s.model, &s.model.component_pieces(c), false, |i, a, b| {
            if i == 1 {
                strokes.push((a, b));
            }
        });
        let shown = |x| strokes.iter().any(|&(a, b)| geom::dist_to_segment(P2(x, 250.0), a, b) < 1e-4);
        assert!(shown(500.0), "the opening exposes the lower form's edge");
        assert!(!shown(150.0) && !shown(850.0), "the upper solid hides the rest of the edge");
    }

    #[test]
    fn component_plan_edge_callback_keeps_the_same_piece_for_both_sides_of_a_project_cut() {
        let mut s = Session::new();
        s.script(
            r#"family {"name":"Two forms","types":{"A":{}},"forms":[{"profile":[[0,0],[1200,0],[1200,300],[0,300]],"from":100,"to":400},{"profile":[[1500,0],[1700,0],[1700,300],[1500,300]],"from":100,"to":400}]}
family {"name":"Cutter","types":{"A":{}},"options":{"cut_with_voids_when_loaded":true},"forms":[{"void":true,"cuts":"host","profile":[[500,-100],[700,-100],[700,400],[500,400]],"from":0,"to":500}]}
component {"family":"Two forms","at":[0,0]}
component {"family":"Cutter","at":[0,0]}"#,
        )
        .unwrap();
        let id = |family| {
            s.model.elements.iter().find_map(|(&id, e)| matches!(e, Element::Component(c) if c.family == family).then_some(id)).unwrap()
        };
        let (target, cutter) = (id("Two forms"), id("Cutter"));
        s.execute("cut_geometry", &serde_json::json!({"target": target, "cutter": cutter})).unwrap();
        let Some(Element::Component(c)) = s.model.elements.get(target) else { panic!("expected the cut component") };
        let pieces = s.model.component_pieces(c);
        assert_eq!(pieces.len(), 2, "the two authored pieces are still distinct");
        let mut d = Drawing::new(View { cx: 0.0, cy: 0.0, scale: 1.0, width: 800, height: 600, angle: 0.0 });
        d.owner = Some(target);
        let mut strokes = vec![Vec::new(); pieces.len()];
        component(&mut d, &s.model, &pieces, false, |i, a, b| strokes[i].push((a, b)));
        for (p, expected) in
            [(P2(500.0, 137.0), Some(0)), (P2(700.0, 137.0), Some(0)), (P2(1500.0, 137.0), Some(1)), (P2(600.0, 0.0), None)]
        {
            let owner = strokes.iter().position(|edges| edges.iter().any(|&(a, b)| geom::dist_to_segment(p, a, b) < 1e-4));
            assert_eq!(owner, expected, "projected edge at {p:?}");
        }
    }

    #[test]
    fn painted_top_cache_matches_fresh_geometry_for_a_turned_copy_with_the_same_face_paint() {
        use crate::component_paint_tests::{paint, project, run};
        use serde_json::json;

        let (mut s, first) = project();
        run(&mut s, "fill_pattern", json!({"name": "Tiles", "target": "model", "lines": [{"angle": 0, "spacing": 100}]}));
        run(&mut s, "material", json!({"name": "Tile", "color": [200, 200, 200], "surface": "Tiles"}));
        let copy = run(&mut s, "component", json!({"family": "Box", "type": "A", "at": [2000, 1100], "angle": 30}))["id"].as_u64().unwrap();
        let plain =
            run(&mut s, "component", json!({"family": "Box", "type": "A", "at": [2000, 1100], "angle": 30}))["id"].as_u64().unwrap();
        for id in [first, copy] {
            paint(&mut s, id, json!("end"), json!("Tile"));
        }
        paint(&mut s, plain, json!("end"), json!("Red"));

        let m = &s.model;
        let view = View { angle: 0.0, scale: 0.4, cx: 1500.0, cy: 1000.0, width: 1400, height: 900 };
        let mut components = crate::component_geometry::Components::new(m);
        let mut painted = PaintedTops::default();
        for (id, entries, shows) in [(first, 1, true), (copy, 1, true), (plain, 2, false)] {
            let Some(Element::Component(c)) = m.elements.get(id) else { panic!("expected component {id}") };
            let pieces = components.pieces(c);
            let (mut shared, mut fresh) = (Drawing::new(view), Drawing::new(view));
            painted.draw(&mut shared, m, Some((crate::family::Fineness::DEFAULT, components.local(c))), c, &pieces, (1200.0, -100.0));
            painted.draw(&mut fresh, m, None, c, &pieces, (1200.0, -100.0));
            assert_eq!(painted.shared.len(), entries);
            assert_eq!(!shared.prims.is_empty(), shows);
            assert_eq!(svg(&shared), svg(&fresh));
        }
    }

    #[test]
    fn painted_top_cache_keeps_default_and_refined_copies_distinct() {
        use crate::component_paint_tests::run;
        use serde_json::json;

        let mut s = Session::new();
        run(&mut s, "fill_pattern", json!({"name": "Tiles", "target": "model", "lines": [{"angle": 0, "spacing": 100}]}));
        run(&mut s, "material", json!({"name": "Tile", "color": [200, 200, 200], "surface": "Tiles"}));
        run(
            &mut s,
            "family",
            json!({"name": "Disc", "types": {"A": {}}, "forms": [{"circle": {"centre": [0, 0], "radius": 600}, "to": 400}]}),
        );
        let m = &mut s;
        let ids = [20000, 0].map(|x| {
            let id = run(m, "component", json!({"family": "Disc", "at": [x, 0]}))["id"].as_u64().unwrap();
            run(m, "paint", json!({"id": id, "face": "all", "material": "Tile"}));
            id
        });
        let m = &s.model;
        let view = View { angle: 0., cx: 0., cy: 0., width: 500, height: 500, scale: 4. };
        let mut components = crate::component_geometry::Components::for_view(m, &view);
        let mut painted = PaintedTops::default();
        for (i, id) in ids.into_iter().enumerate() {
            let Some(Element::Component(c)) = m.elements.get(id) else { panic!("component") };
            let pieces = components.pieces(c);
            let (mut shared, mut fresh) = (Drawing::new(view), Drawing::new(view));
            painted.draw(&mut shared, m, Some((components.fineness(c), components.local(c))), c, &pieces, (1200., -100.));
            painted.draw(&mut fresh, m, None, c, &pieces, (1200., -100.));
            assert_eq!(painted.shared.len(), i + 1);
            assert_eq!(svg(&shared), svg(&fresh));
        }
    }

    /// A plan drawn near its view shows what the whole plan shows there, pixel for pixel, and leaves out what lies far off:
    /// the sample house, and a row of rooms with doors, a floor and a tag 60 m east of it, seen from each, zoomed in and out.
    #[test]
    fn a_plan_drawn_near_its_view_shows_what_the_whole_plan_shows_there() {
        let mut s = Session::new();
        s.script(crate::sample::SAMPLE).unwrap();
        s.script(
            r#"wall {"points": [[60000, 0], [60000, 5000], [84000, 5000], [84000, 0]], "closed": true, "type": "Exterior - 300mm"}
            wall {"points": [[64000, 0], [64000, 5000]], "type": "Interior - 100mm"}
            wall {"points": [[72000, 0], [72000, 5000]], "type": "Interior - 100mm"}
            door {"at": [62000, 0], "type": "Single 800 x 2100"}
            door {"at": [64000, 2500], "type": "Single 800 x 2100"}
            floor {"boundary": [[60000, 0], [84000, 0], [84000, 5000], [60000, 5000]]}
            room {"point": [62000, 2500], "name": "Far"}
            room {"point": [78000, 2500], "name": "Farther"}
            tag {}"#,
        )
        .unwrap();
        let level = s.model.levels().into_iter().next().unwrap().0;
        let fit = plan_fit(&s.model, level, 600, 400, false);
        let mut fewer = false;
        for (zoom, at) in [(1.0, (fit.cx, fit.cy)), (4.0, (5000.0, 4000.0)), (8.0, (64000.0, 2500.0)), (3.0, (30000.0, 2000.0))] {
            let view = View { scale: fit.scale * zoom, cx: at.0, cy: at.1, ..fit };
            let (all, near) = (draw(&s.model, level, view), draw_near(&s.model, level, view));
            fewer |= near.prims.len() < all.prims.len();
            assert!(
                rgba(&all, None).unwrap() == rgba(&near, None).unwrap(),
                "zoom {zoom} at {at:?}: the plan near its view isn't the whole plan there"
            );
            let (all, near) = (draw_ceiling(&s.model, level, view), draw_ceiling_near(&s.model, level, view));
            assert!(
                rgba(&all, None).unwrap() == rgba(&near, None).unwrap(),
                "zoom {zoom} at {at:?}: the ceiling plan near its view isn't the whole one"
            );
        }
        assert!(fewer, "a plan near its view drew all of it everywhere");
    }

    fn text_carrier_frame_matches_fallback(d: &Drawing) {
        let mut seen = 0;
        for p in &d.prims {
            if let Prim::Text { frame, layout, fallback } = p {
                let mut fresh = Drawing::new(d.view);
                lettering_fallback(&mut fresh, layout, *frame, INK);
                let a: Vec<_> = fresh.prims.iter().flat_map(Prim::points).collect();
                let b: Vec<_> = fallback.iter().flat_map(Prim::points).collect();
                assert_eq!(a.len(), b.len());
                assert!(a.iter().zip(b).all(|(a, b)| (a.0 - b.0).hypot(a.1 - b.1) < 0.001));
                seen += 1;
            }
        }
        assert!(seen > 0);
    }

    #[test]
    fn a_turned_picture_keeps_its_middle() {
        let p = Prim::Image {
            at: (10.0, 20.0),
            width: 4,
            height: 2,
            rgba: vec![0; 4 * 2 * 4],
            ink: false,
            angle: std::f32::consts::FRAC_PI_2,
            full: None,
        };
        let mut pts = p.points();
        pts.sort_by(|a, b| a.partial_cmp(b).unwrap());
        // The plain corners (10,20), (14,20), (14,22), (10,22) turned a quarter about (12,21).
        assert_eq!(pts, vec![(11.0, 19.0), (11.0, 23.0), (13.0, 19.0), (13.0, 23.0)]);
    }

    #[test]
    fn text_carrier_angled_section_underlay_frame_matches_fallback() {
        let mut s = Session::new();
        let source = s.execute("section", &serde_json::json!({"start":[-1000,0], "end":[1000,0]})).unwrap()["id"].as_u64().unwrap();
        s.execute("text", &serde_json::json!({"view":source, "text":"AV note", "at":[1000,0], "angle":17})).unwrap();
        s.execute("underlay", &serde_json::json!({"view":"Level 1", "source":source, "angle":31, "hide_annotation":false})).unwrap();
        let view = View { angle: 0.0, scale: 0.1, cx: 0.0, cy: 0.0, width: 400, height: 300 };
        let under = crate::underlay::draw_cancellable(&s.model, None, 100000, view, &|| false).unwrap().unwrap();
        text_carrier_frame_matches_fallback(&under.drawing);
    }

    #[test]
    fn text_carrier_fallback_is_exact() {
        let mut s = Session::new();
        s.script(
            r#"text {"text":"note", "at":[0,0]}
            grid {"start":[0,-2000], "end":[0,8000]}"#,
        )
        .unwrap();
        let id = *s.model.elements.iter().find(|(_, e)| matches!(e, Element::Text(_))).unwrap().0;
        let grids = plan(&s.model, 100000, 400, 300);
        assert_eq!(grids.prims.iter().filter(|p| matches!(p, Prim::Text { .. })).count(), 1, "no grid-bubble carriers");
        s.execute(
            "graphics",
            &serde_json::json!({"view":100000,"elements":{id.to_string():{
                "projection":{"color":"#cc5511", "fill":"#1155cc", "weight":8}, "halftone":true
            }}}),
        )
        .unwrap();
        for font in [crate::text::SANS, crate::text::LETTERING] {
            let t = crate::text::TextType { font: font.into(), ..Default::default() };
            let layout = crate::text::layout(&t, "AV g\nNotes 123", &[crate::text::Style { underline: true, ..Default::default() }]);
            let frame = NoteFrame { at: (24.0, 30.0), k: 5.0, angle: 0.3 };
            let view = View { angle: 0.0, scale: 1.0, cx: 0.0, cy: 0.0, width: 240, height: 160 };
            let make = |wrapped| {
                let mut d = Drawing::new(view);
                d.own(Some(100010));
                d.push(Prim::Fill { rings: vec![vec![(0.0, 0.0), (220.0, 0.0), (220.0, 150.0), (0.0, 150.0)]], color: POCHE });
                d.own(Some(id));
                if wrapped {
                    super::lettering(&mut d, &layout, frame, INK);
                } else {
                    lettering_fallback(&mut d, &layout, frame, INK);
                }
                d.own(Some(100012));
                d.stroke(vec![(30.0, 40.0), (160.0, 40.0)], Pen::PROJECTION, REFERENCE_PLANE, None, false);
                d
            };
            let (mut wrapped, mut plain) = (make(true), make(false));
            assert_eq!(wrapped.prims.len(), 3);
            let Prim::Text { layout: carried, frame: placed, .. } = &wrapped.prims[1] else { panic!("no text carrier") };
            assert_eq!((&**carried, *placed), (&layout, frame));
            let same = |a: &Drawing, b: &Drawing| {
                assert_eq!(svg(a), svg(b));
                assert_eq!(rgba(a, None).unwrap(), rgba(b, None).unwrap());
                for x in (10..180).step_by(7) {
                    for y in (15..120).step_by(7) {
                        assert_eq!(a.pick_all((x as f32, y as f32), 2.0), b.pick_all((x as f32, y as f32), 2.0));
                    }
                }
                for crossing in [true, false] {
                    assert_eq!(a.in_box((20.0, 20.0), (100.0, 80.0), crossing), b.in_box((20.0, 20.0), (100.0, 80.0), crossing));
                }
                assert_eq!(crate::pdf::pdf(&[(a, P2(48.0, 32.0))]), crate::pdf::pdf(&[(b, P2(48.0, 32.0))]));
            };
            same(&wrapped, &plain);
            same(&wrapped.cropped((42.0, 35.0), (142.0, 90.0)).0, &plain.cropped((42.0, 35.0), (142.0, 90.0)).0);
            for d in [&mut wrapped, &mut plain] {
                d.prims = std::mem::take(&mut d.prims).into_iter().map(|p| p.moved(7.0, -4.0)).collect();
            }
            same(&wrapped, &plain);
            text_carrier_frame_matches_fallback(&wrapped);
            text_carrier_frame_matches_fallback(&wrapped.cropped((-10.0, -10.0), (250.0, 170.0)).0);
            let mut grown = make(true);
            grown.k = 1.7;
            grown.grow(0, (13.0, 19.0));
            text_carrier_frame_matches_fallback(&grown);
            let setup = crate::export::page::PageSetup { colour: crate::export::page::Colour::Grey, hairlines: true, ..Default::default() };
            same(&crate::export::formats::styled(&wrapped, &setup).unwrap(), &crate::export::formats::styled(&plain, &setup).unwrap());
            for d in [&mut wrapped, &mut plain] {
                Look::of(&s.model, 100000).dress(d);
            }
            same(&wrapped, &plain);
        }
    }

    #[test]
    fn a_plan_is_fitted_where_its_drawing_stands_without_being_drawn() {
        let s = house();
        for (id, _) in s.model.levels() {
            for (w, h) in [(800, 600), (1600, 1000), (240, 160)] {
                assert_eq!(plan_fit(&s.model, id, w, h, false), plan(&s.model, id, w, h).view, "{id} {w} x {h}");
                assert_eq!(plan_fit(&s.model, id, w, h, true), ceiling_plan(&s.model, id, w, h).view, "{id} {w} x {h} up");
            }
        }
    }

    /// A room type's colour fills its rooms' regions on the plan, under their names, and a project file keeps it.
    #[test]
    fn a_rooms_colour_fills_its_region_on_the_plan_and_the_file_keeps_it() {
        let mut s = house();
        let room = s.model.elements.iter().find(|(_, e)| matches!(e, Element::Room(_))).map(|(id, _)| *id).unwrap();
        let level = s.model.levels()[0].0;
        let view = View { angle: 0.0, scale: 0.05, cx: 4000.0, cy: 3000.0, width: 800, height: 600 };
        let fills = |m: &Model| {
            draw(m, level, view).prims.iter().filter(|p| matches!(p, Prim::Fill { color, .. } if *color == Rgb(200, 120, 40))).count()
        };
        assert_eq!(fills(&s.model), 0);
        // The colour is its type's; a room has none of its own.
        assert!(s.execute("modify", &serde_json::json!({"ids": [room], "colour": [200, 120, 40]})).unwrap_err().contains("its type's"));
        s.execute("type", &serde_json::json!({"category": "room", "name": "Standard", "colour": [200, 120, 40]})).unwrap();
        assert_eq!(fills(&s.model), 1, "its region, in its colour");
        let (back, left_out) = Model::read(&s.model.to_json().unwrap()).unwrap();
        assert!(left_out.is_empty() && fills(&back) == 1, "{left_out:?}");
    }

    /// F10: a family window whose void runs straight through the wall (its slice a rectangle from face to face, no corner
    /// between) draws both jambs across the wall, heavy, as one whose slice has a point in the wall's middle does.
    #[test]
    fn a_void_straight_through_the_wall_draws_both_jambs() {
        let mut s = Session::new();
        s.script(include_str!("../../../ci/family-window.txt")).unwrap();
        let level = s.model.levels()[0].0;
        let view = View { angle: 0.0, scale: 0.2, cx: 4000.0, cy: 0.0, width: 800, height: 600 };
        let d = draw(&s.model, level, view);
        // The south window, 1200 x 1500 at 4000: its jambs at 3400 and 4600, from the exterior face (y -100) to the interior's.
        for x in [3400.0, 4600.0] {
            let across = d.prims.iter().any(|p| match p {
                Prim::Line { pts, width, .. } if pts.len() == 2 && *width >= 2.0 => {
                    let (a, b) = (view.mm(pts[0]), view.mm(pts[1]));
                    (a.0 - x).abs() < 1.0 && (b.0 - x).abs() < 1.0 && (a.1 - b.1).abs() > 190.0
                }
                _ => false,
            });
            assert!(across, "a jamb across the wall at {x}");
        }
    }

    /// A room's colour lies behind the model, as Revit's colour fill does: a floor's solid fill doesn't hide it, the floor's
    /// pattern lines and whatever stands in the room are drawn over it.
    #[test]
    fn a_rooms_colour_is_under_the_model_and_over_a_floors_solid_fill() {
        let mut s = house();
        let level = s.model.levels()[0].0;
        s.script(
            r#"floor {"boundary": [[0,0],[8000,0],[8000,6000],[0,6000]]}
               column {"at": [6000, 4500]}
               type {"category": "room", "name": "Standard", "colour": [255, 0, 255]}"#,
        )
        .unwrap();
        let style = serde_json::json!({
            "foreground": {"pattern": "Horizontal", "color": [0, 0, 0]},
            "background": {"pattern": "Solid fill", "color": [255, 128, 64]}
        });
        s.execute("graphics", &serde_json::json!({"view": "Level 1", "categories": {"floor": {"projection": style}}})).unwrap();
        let d = draw(&s.model, level, View { angle: 0.0, scale: 0.1, cx: 4000.0, cy: 3000.0, width: 1000, height: 800 });
        let pm = tiny_skia::Pixmap::decode_png(&png(&d).unwrap()).unwrap();
        // The room's inside, clear of its walls, its name and the column.
        let (lo, hi) = (d.view.px(P2(500.0, 2000.0)), d.view.px(P2(3000.0, 500.0)));
        let (mut pink, mut orange, mut black) = (0, 0, 0);
        for y in lo.1.min(hi.1) as u32..lo.1.max(hi.1) as u32 {
            for x in lo.0 as u32..hi.0 as u32 {
                let c = pm.pixel(x, y).unwrap();
                match (c.red(), c.green(), c.blue()) {
                    (255, 0, 255) => pink += 1,
                    (255, 128, 64) => orange += 1,
                    // A thin line's pixels are its ink mixed with what is under it.
                    _ => black += 1,
                }
            }
        }
        assert_eq!(orange, 0, "the floor's solid fill is under the room's colour");
        assert!(pink > 10_000, "the room's colour shows: {pink}");
        assert!(black > 500, "the floor's pattern lines are over it: {black}");
        let column = pixel(&png(&d).unwrap(), d.view.px(P2(6000.0, 4500.0)));
        assert_ne!(column, (255, 0, 255), "a column in the room is over its colour");
        // Where no room is, the floor's solid fill is seen as before.
        s.execute("type", &serde_json::json!({"category": "room", "name": "Standard", "colour": null})).unwrap();
        let d = draw(&s.model, level, d.view);
        assert_eq!(pixel(&png(&d).unwrap(), d.view.px(P2(1000.0, 1020.0))), (255, 128, 64));
    }

    fn house() -> Session {
        let mut s = Session::new();
        s.script(
            r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
               door {"at": [2000, 0]}
               window {"at": [8000, 3000]}
               room {"point": [4000, 3000], "name": "Living"}
               grid {"start": [0, -2000], "end": [0, 8000]}"#,
        )
        .unwrap();
        s
    }

    fn pixel(png: &[u8], (x, y): (f32, f32)) -> (u8, u8, u8) {
        let pm = tiny_skia::Pixmap::decode_png(png).unwrap();
        let c = pm.pixel(x as u32, y as u32).unwrap();
        (c.red(), c.green(), c.blue())
    }

    /// The pixels element `id`'s lettering takes: left, top, right, bottom.
    fn text_box(d: &Drawing, id: Id) -> Option<[f32; 4]> {
        let mut b: Option<[f32; 4]> = None;
        for (i, p) in d.prims.iter().enumerate() {
            if d.owners.get(i) != Some(&Some(id)) || d.parts.get(i) != Some(&Part::Text) {
                continue;
            }
            let Prim::Line { pts, .. } = p else { continue };
            for q in pts {
                b = Some(match b {
                    None => [q.0, q.1, q.0, q.1],
                    Some([l, t, r, bot]) => [l.min(q.0), t.min(q.1), r.max(q.0), bot.max(q.1)],
                });
            }
        }
        b
    }

    /// Without its lookup a model finds its levels and hosts by going through every element, for each element it prepares:
    /// 116 s for the 100-storey tower, not 2 s. Every way of making a work builds it first.
    #[test]
    fn a_works_elements_are_in_id_order_and_each_finds_its_box() {
        let m = crate::sample::tower::drawn(crate::sample::tower::Plate::SMALL, 2, Default::default()).unwrap();
        for work in [SectionWork::new(&m), SectionWork::new_deferred(&m), SectionCache::default().work(&m)] {
            assert!(work.placed.windows(2).all(|w| w[0].0 < w[1].0), "by id, as a box is searched for");
            for ((id, _), b) in work.placed.iter().zip(&work.boxes) {
                assert_eq!(work.box_of(*id), b.as_ref());
            }
        }
    }

    #[test]
    fn every_section_work_prepares_on_a_built_lookup() {
        let s = house();
        let never = || false;
        type Maker<'a> = (&'a str, &'a dyn Fn(&Model));
        let makers: [Maker; 5] = [
            ("new", &|m| drop(SectionWork::new(m))),
            ("new_cancellable", &|m| drop(SectionWork::new_cancellable(m, &never))),
            ("new_deferred", &|m| drop(SectionWork::new_deferred(m))),
            ("new_deferred_cancellable", &|m| drop(SectionWork::new_deferred_cancellable(m, &never))),
            ("SectionCache::work", &|m| drop(SectionCache::default().work(m))),
        ];
        for (name, make) in makers {
            let bare = (*s.model).clone();
            assert!(bare.derived.made(&bare.elements).is_none(), "a copy starts without its lookup");
            make(&bare);
            assert!(bare.derived.made(&bare.elements).is_some(), "{name} prepared without the model's lookup");
        }
    }

    #[test]
    fn deferred_component_queries_keep_the_full_geometry_oracles() {
        let mut s = house();
        s.execute("component", &serde_json::json!({"family":"Desk","type":"1400 x 700","at":[4000,3000],"offset":300})).unwrap();
        let id = s.execute("section", &serde_json::json!({"start":[-1000,-1000],"end":[9000,-1000]})).unwrap()["id"].as_u64().unwrap();
        let work = SectionWork::new_deferred(&s.model);
        let view = section_fit_with(&s.model, &work, id, 400, 300);
        let overlay = SectionOverlay::new(&s.model, &work, id, view);
        let picture = section_picture_with(&s.model, &work, id, view, &[]).unwrap();
        assert!(!png(&overlay.draw(&s.model, Some(&picture))).unwrap().is_empty());
        assert_eq!(work.preparation_stats().resolved_components, 0);
    }

    #[test]
    fn cancelled_section_stages_do_not_publish_partial_geometry_or_pictures() {
        let mut s = house();
        let id = s.execute("section", &serde_json::json!({"start": [-1000,3000], "end": [9000,3000]})).unwrap()["id"].as_u64().unwrap();
        assert!(SectionWork::new_cancellable(&s.model, &|| true).is_none());
        let calls = std::sync::atomic::AtomicUsize::new(0);
        assert!(SectionWork::new_cancellable(&s.model, &|| calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed) >= 3).is_none());
        assert!(calls.load(std::sync::atomic::Ordering::Relaxed) <= 6, "geometry must stop within a few cancellation checkpoints");
        let work = SectionWork::new(&s.model);
        let view = section_fit(&s.model, id, 400, 300);
        assert!(SectionOverlay::new_cancellable(&s.model, &work, id, view, &|| true).is_none());
        assert!(section_picture_cancellable(&s.model, &work, id, view, &[], &|| true).is_none());
        let picture = section_picture_cancellable(&s.model, &work, id, view, &[], &|| false).unwrap();
        picture.same_as(&section_picture(&s.model, id, view, &[]).unwrap()).unwrap();
    }

    #[test]
    fn retained_section_tints_match_fresh_pictures_and_region_ink() {
        let mut s = house();
        let id = s.execute("section", &serde_json::json!({"start": [-1000,3000], "end": [9000,3000]})).unwrap()["id"].as_u64().unwrap();
        s.execute(
            "filled_region",
            &serde_json::json!({"view": id, "type": "Crosshatch", "sketch": [
                [[0,0],[10000,0]], [[10000,0],[10000,4000]], [[10000,4000],[0,4000]], [[0,4000],[0,0]]
            ]}),
        )
        .unwrap();
        let view = section_fit(&s.model, id, 400, 300);
        let work = SectionWork::new(&s.model);
        let overlay = SectionOverlay::new(&s.model, &work, id, view);
        for (level, ends) in overlay.levels() {
            assert_eq!(Some(*ends), level_ends(&s.model, *level, id));
        }
        let mut image = section_picture(&s.model, id, view, &[]).unwrap();
        let original = image.rgba.clone();
        let visible: Vec<_> = image.shows().into_iter().collect();
        assert!(!visible.is_empty());
        let mut paints: Vec<_> = visible.iter().map(|id| vec![(*id, Rgb(37, 99, 235))]).collect();
        paints.push(visible.iter().map(|id| (*id, Rgb(220, 40, 60))).collect());
        paints.push(vec![]);
        for tints in paints {
            assert!(image.retint_section(&tints));
            if !tints.is_empty() {
                assert_ne!(image.rgba, original, "the fixture must exercise tinted pixels");
            }
            let fresh = section_picture(&s.model, id, view, &tints).unwrap();
            image.same_as(&fresh).unwrap();
            // The window's drawing leaves the name to the window: with it lettered, it is the image's.
            let mut kept = overlay.draw(&s.model, Some(&image));
            section_title(&mut kept, &s.model.section_geometry(id).unwrap().name);
            assert_eq!(png(&kept).unwrap(), png(&section_over(&s.model, id, view, &fresh)).unwrap());
        }
        assert_eq!(image.rgba, original, "clearing selection restores the original paint");
    }

    #[test]
    fn plans_fill_cut_walls_with_poche_and_open_them_at_doors() {
        let s = house();
        let d = plan(&s.model, 100000, 800, 600);
        let png = png(&d).unwrap();
        assert_eq!(pixel(&png, d.view.px(P2(6000.0, 0.0))), (POCHE.0, POCHE.1, POCHE.2), "solid wall");
        assert_eq!(pixel(&png, d.view.px(P2(2000.0, 0.0))), (255, 255, 255), "the door's gap");
        assert_eq!(pixel(&png, d.view.px(P2(1000.0, 5000.0))), (255, 255, 255), "the room, away from its tag");
    }

    #[test]
    fn wall_corners_close_solid_without_a_notch() {
        let s = house();
        let d = plan(&s.model, 100000, 800, 600);
        let png = png(&d).unwrap();
        // Where the top and right walls overlap, and the square their ends stretch over, inside their outline.
        assert_eq!(pixel(&png, d.view.px(P2(8000.0, 6000.0))), (POCHE.0, POCHE.1, POCHE.2));
        assert_eq!(pixel(&png, d.view.px(P2(8020.0, 6020.0))), (POCHE.0, POCHE.1, POCHE.2));
    }

    /// Every pixel of the plan inside `outline` (`MARGIN` mm in from its edge, where its own inked edge ends) is poche: nothing is
    /// drawn inside a column.
    fn solid_inside(d: &Drawing, png: &[u8], outline: &[P2], what: &str) {
        let (lo, hi) = outline.iter().fold((P2(f64::MAX, f64::MAX), P2(f64::MIN, f64::MIN)), |(lo, hi), q| {
            (P2(lo.0.min(q.0), lo.1.min(q.1)), P2(hi.0.max(q.0), hi.1.max(q.1)))
        });
        // Decoded once: `pixel` would decode the picture for each point.
        let pm = tiny_skia::Pixmap::decode_png(png).unwrap();
        let (mut x, mut seen) = (lo.0 + MARGIN, 0);
        while x < hi.0 - MARGIN {
            let mut y = lo.1 + MARGIN;
            while y < hi.1 - MARGIN {
                if geom::contains(outline, P2(x, y)) {
                    let (px, py) = d.view.px(P2(x, y));
                    let c = pm.pixel(px as u32, py as u32).unwrap();
                    assert_eq!((c.red(), c.green(), c.blue()), (POCHE.0, POCHE.1, POCHE.2), "{what}: ({x}, {y}) is inked");
                    seen += 1;
                }
                y += 10.0;
            }
            x += 10.0;
        }
        assert!(seen > 100, "{what}: only {seen} points were looked at");
    }

    #[test]
    fn a_wall_that_meets_a_column_leaves_the_column_solid_and_unlined() {
        let mut s = Session::new();
        // A 300 x 300 column at 3000, 0. A plain wall runs into it from the west, ending at its centre; a layered one (a finish layer
        // and a structure layer, 150 mm each, which draw a line between them) starts at its right edge's middle, flush with it, and runs east;
        // a third runs right through it, north to south.
        s.script(
            r#"type {"category": "wall", "name": "Cavity", "layers": [{"function": "finish", "thickness": 150}, {"function": "structure", "thickness": 150}]}
               type {"category": "column", "name": "Square 300", "width": 300, "depth": 300}
               column {"at": [3000, 0], "type": "Square 300"}
               wall {"points": [[0, 0], [3000, 0]], "type": "Generic - 200mm"}
               wall {"points": [[3150, 0], [6000, 0]], "type": "Cavity"}
               wall {"points": [[3000, -2000], [3000, 2000]], "type": "Cavity"}"#,
        )
        .unwrap();
        let column = s.model.elements.values().find(|e| e.column().is_some()).unwrap();
        let outline = s.model.column_outline(column);
        let d = plan(&s.model, 100000, 1600, 500);
        let png = png(&d).unwrap();
        solid_inside(&d, &png, &outline, "the column");
        // And where the flush wall's end meets the column's edge there is no seam either, on its structure side (the finish side is
        // the layer's own tint, and the line between the layers, at 0, starts there).
        for (x, y) in [(3140.0, -100.0), (3140.0, -50.0), (3150.0, -100.0), (3150.0, -50.0)] {
            assert_eq!(pixel(&png, d.view.px(P2(x, y))), (POCHE.0, POCHE.1, POCHE.2), "no seam at {x}, {y}");
        }
    }

    #[test]
    fn walls_meet_at_any_angle_without_a_seam_and_show_their_layers_and_arcs() {
        let mut s = Session::new();
        s.script(
            r#"type {"category": "wall", "name": "Cavity", "layers": [{"function": "finish", "thickness": 100}, {"function": "structure", "thickness": 200}]}
               wall {"points": [[0, 0], [0, 4000], [4000, 6309.401]], "type": "Cavity"}
               wall {"points": [[6000, 0], [10000, 0]], "arc": 90}"#,
        )
        .unwrap();
        let d = plan(&s.model, 100000, 800, 600);
        let png = png(&d).unwrap();
        let at = |x: f64, y: f64| pixel(&png, d.view.px(P2(x, y)));
        // Where the two walls meet at 120°, solid: no seam down their mitre.
        assert_eq!(at(0.0, 4000.0), (POCHE.0, POCHE.1, POCHE.2));
        // Going north, its exterior is west: the finish there lighter than the structure, a line between.
        assert_eq!((at(-100.0, 2000.0), at(50.0, 2000.0)), ((LIGHT_POCHE.0, LIGHT_POCHE.1, LIGHT_POCHE.2), (POCHE.0, POCHE.1, POCHE.2)));
        assert!(at(-50.0, 2000.0).0 < 100);
        // A quarter circle turning left from west to east bulges south: its crown solid, its chord's middle clear.
        assert_eq!((at(8000.0, 2000.0 - 2828.427), at(8000.0, 0.0)), ((POCHE.0, POCHE.1, POCHE.2), (PAPER.0, PAPER.1, PAPER.2)));
    }

    #[test]
    fn a_plan_of_another_level_leaves_these_walls_out() {
        let s = house();
        let d = plan(&s.model, 100001, 800, 600);
        assert!(!d.prims.is_empty(), "the grid and the view title still show");
        assert!(!d.prims.iter().any(|p| matches!(p, Prim::Fill { color, .. } if *color == POCHE)));
    }

    #[test]
    fn a_plan_drawn_at_a_given_view_maps_the_model_through_it() {
        let s = house();
        let fitted = plan(&s.model, 100000, 800, 600);
        let window = draw(&s.model, 100000, fitted.view);
        let n = window.prims.len();
        assert!(n < fitted.prims.len() && fitted.owners[..n] == window.owners[..], "the same display list, with an image's title after it");
        assert!(fitted.owners[n..].iter().all(Option::is_none));
        // Zoomed in twice on the house's top right corner: the corner lands mid-image.
        let view = View { scale: fitted.view.scale * 2.0, cx: 8000.0, cy: 6000.0, ..fitted.view };
        let png = png(&draw(&s.model, 100000, view)).unwrap();
        assert_eq!(pixel(&png, (400.0, 300.0)), (POCHE.0, POCHE.1, POCHE.2));
        let back = view.mm(view.px(P2(1234.0, -567.0)));
        assert!(back.dist(P2(1234.0, -567.0)) < 0.01, "{back:?}");
    }

    #[test]
    fn an_image_of_a_plan_letters_its_name_and_the_window_and_a_sheet_do_not() {
        let s = house();
        // The lettering is lines of no element's, drawn last.
        let title = |d: &Drawing| d.owners.last() == Some(&None);
        let fitted = plan(&s.model, 100000, 800, 600);
        assert!(title(&fitted), "an image names its view at its bottom left");
        assert!(title(&ceiling_plan(&s.model, 100000, 800, 600)));
        assert!(!title(&draw(&s.model, 100000, fitted.view)), "the tab names it in the window");
        assert!(!title(&draw_ceiling(&s.model, 100000, fitted.view)));
        assert!(!title(&draw_at(&s.model, 100000, fitted.view, 1.0)), "and the viewport under it on a sheet");
    }

    #[test]
    fn every_primitive_names_the_element_it_draws() {
        let s = house();
        let d = plan(&s.model, 100000, 800, 600);
        assert_eq!(d.owners.len(), d.prims.len());
        // Walls 100002 to 100005, then the door, the window, the room and the grid.
        for id in 100_002..=100_009 {
            assert!(d.owners.contains(&Some(id)), "element {id} draws nothing");
        }
        assert_eq!(d.owners.last(), Some(&None), "the view title belongs to no element");
    }

    #[test]
    fn pick_finds_the_element_drawn_nearest_a_point() {
        let s = house();
        let d = plan(&s.model, 100000, 800, 600);
        let at = |x, y| d.view.px(P2(x, y));
        assert_eq!(d.pick(at(2000.0, 0.0), 4.0), Some(100006), "the door, drawn over its wall");
        assert_eq!(d.pick(at(6000.0, 0.0), 4.0), Some(100002), "the wall");
        assert_eq!(d.pick(at(0.0, 3000.0), 4.0), Some(100005), "the wall, under a grid line on its centre line");
        let (x, y) = at(6000.0, -100.0);
        assert_eq!(d.pick((x, y + 3.0), 4.0), Some(100002), "just outside the wall's face");
        assert_eq!(d.pick(at(8000.0, 3000.0), 4.0), Some(100007), "the window");
        assert_eq!(d.pick(at(4000.0, 3000.0), 10.0), Some(100008), "the room, by its tag");
        assert_eq!(d.pick(at(0.0, -1500.0), 4.0), Some(100009), "the grid line");
        assert_eq!(d.pick(at(4000.0, 1200.0), 4.0), None, "the floor of the room, away from its tag");
    }

    #[test]
    fn pick_all_lists_what_is_near_and_boxes_select_inside_or_crossing() {
        let s = house();
        let d = plan(&s.model, 100000, 800, 600);
        let at = |x, y| d.view.px(P2(x, y));
        assert_eq!(d.pick_all(at(2000.0, 0.0), 4.0), [100006, 100002], "the door, then its wall: Tab's order");
        // A box around the window, across the wall it's in.
        let (a, b) = (at(7000.0, 2000.0), at(9000.0, 4000.0));
        assert_eq!(d.in_box(a, b, false), [100007], "a window selects what is all inside");
        assert_eq!(d.in_box(b, a, true), [100003, 100007], "a crossing box also what it touches");
    }

    #[test]
    fn a_tag_on_a_wall_or_a_room_draws_its_label_as_plain_text_over_the_plan() {
        let mut s = house();
        // The wall's type, and the room's area, each a little up and to the right of the point it names.
        let first = |cat: &str| s.model.elements.iter().find(|(_, e)| e.category() == cat).map(|(id, _)| *id).unwrap();
        let (wall_id, room_id) = (first("wall"), first("room"));
        s.script(&format!("tag {{\"ids\": [{wall_id}], \"leader\": true}}\ntag {{\"ids\": [{room_id}], \"label\": \"Area\"}}")).unwrap();
        let d = plan(&s.model, 100000, 800, 600);
        let png = png(&d).unwrap();
        let tag_on = |host: Id| {
            s.model.elements.iter().find_map(|(id, e)| match e {
                Element::Tag(t) if t.host == s.model.guid(host) => Some((*id, s.model.tag_head(t).unwrap().1)),
                _ => None,
            })
        };
        let (wall, room) = (tag_on(wall_id), tag_on(room_id));
        let ((wall_tag, wall_head), (room_tag, room_head)) = (wall.unwrap(), room.unwrap());
        assert_eq!((wall_head, room_head), (P2(4400.0, 400.0), P2(4400.0, 3400.0)));
        // Picked where it is drawn, and no box round it: the paper fill stops short of a ring the way a door's box has.
        assert_eq!(d.pick(d.view.px(wall_head), 2.0), Some(wall_tag));
        assert_eq!(d.pick(d.view.px(room_head), 2.0), Some(room_tag));
        let (x, y) = d.view.px(wall_head);
        let (r, g, b) = pixel(&png, (x, y - 8.0));
        assert!(r > 200 && g > 200 && b > 200, "no box above a plain label: {:?}", (r, g, b));
        // Its leader runs from the wall's middle up to the label.
        let (lx, ly) = d.view.px(P2(4200.0, 200.0));
        let (r, g, b) = pixel(&png, (lx, ly));
        assert!(r < 200 && g < 200 && b < 200, "the leader line");
    }

    #[test]
    fn dimensions_and_tags_draw_over_the_plan() {
        let mut s = house();
        // The outer faces of the left and right walls, measured below the house; then every door and window tagged.
        s.script("dimension {\"refs\": [[-100, 3000], [8100, 3000]], \"at\": [4000, -1500]}\ntag {}").unwrap();
        let d = plan(&s.model, 100000, 800, 600);
        let png = png(&d).unwrap();
        let dark = |at: (f32, f32)| {
            let (r, g, b) = pixel(&png, at);
            r < 200 && g < 200 && b < 200
        };
        assert!(dark(d.view.px(P2(1000.0, -1500.0))), "the dimension line");
        assert!(dark(d.view.px(P2(-100.0, -1000.0))), "a witness line, down from the left wall's outer face");
        assert_eq!(d.pick(d.view.px(P2(1000.0, -1500.0)), 4.0), Some(100010));
        // The door's tag, a box outside the wall (the door swings in). The window faces its wall's
        // exterior side, its left: this house is drawn counter-clockwise, so that's in, and so is its tag.
        let (x, y) = d.view.px(P2(2000.0, -500.0));
        // The box is 8 px up from its head, times the annotation's size at this scale (`d.k`, under 1 where the plan is small).
        assert!(dark((x, y - 8.0 * d.k)), "the top of the door tag's box");
        assert_eq!(d.pick((x, y), 2.0), Some(100011));
        assert_eq!(d.pick(d.view.px(P2(7500.0, 3000.0)), 2.0), Some(100012));
    }

    /// The house with a section (11) across it, west to east at y = 3000 so it looks north, and
    /// the South elevation (12).
    fn cut() -> Session {
        let mut s = house();
        s.script("section {\"start\": [-1000, 3000], \"end\": [9000, 3000]}\nelevation {\"facing\": \"south\"}").unwrap();
        s
    }

    #[test]
    fn sections_cut_walls_in_poche_and_show_what_is_beyond() {
        let s = cut();
        let view = section_fit(&s.model, 100010, 800, 600);
        let png = section_png(&s.model, 100010, view).unwrap();
        // Along the section from its start at x = -1000; up from Level 1.
        let at = |x: f64, z: f64| view.px(P2(x + 1000.0, z));
        assert_eq!(pixel(&png, at(40.0, 1500.0)), (POCHE.0, POCHE.1, POCHE.2), "the west wall, cut (beside grid 1, on its centre line)");
        assert_eq!(pixel(&png, at(4000.0, 1500.0)), (255, 255, 255), "the north wall beyond, in hidden line");
        let d = section(&s.model, 100010, view);
        assert_eq!(d.pick(at(0.0, 1500.0), 2.0), Some(100005), "the cut is the wall's to pick");
        assert_eq!(d.pick(at(4000.0, 3000.0), 3.0), Some(100001), "Level 2's line");
        assert_eq!(d.pick(at(0.0, 3200.0), 3.0), Some(100009), "grid 1, where it crosses the section");
    }

    #[test]
    fn a_wall_cut_in_section_draws_the_pen_it_draws_cut_in_plan() {
        let s = cut();
        let view = section_fit(&s.model, 100010, 800, 600);
        let d = section(&s.model, 100010, view);
        let widest = (d.prims.iter().zip(&d.owners))
            .filter_map(|(p, o)| match p {
                Prim::Line { width, .. } if *o == Some(100005) => Some(*width),
                _ => None,
            })
            .fold(0.0, f32::max);
        assert!((widest - d.width(Pen::CUT)).abs() < 1e-4, "{widest} against {}", d.width(Pen::CUT));
    }

    #[test]
    fn elevations_show_the_walls_they_look_at_and_cut_nothing() {
        let s = cut();
        let Some(Element::Elevation(e)) = s.model.elements.get(100011) else { panic!("no elevation") };
        let start = e.start;
        let view = section_fit(&s.model, 100011, 800, 600);
        let png = section_png(&s.model, 100011, view).unwrap();
        // The south wall's face, between the door and the corner, from the south.
        let p = view.px(P2(6000.0 - start.0, 1500.0));
        assert_eq!(pixel(&png, p), (255, 255, 255));
        let d = section(&s.model, 100011, view);
        assert!(d.prims.iter().all(|p| !matches!(p, Prim::Fill { color, .. } if *color == POCHE)), "no cut");
        assert_eq!(d.pick(view.px(P2(0.0 - start.0, 3200.0)), 3.0), Some(100009), "grid 1 runs into what it sees");
        assert_eq!(
            view3d::Scene::new(&s.model)
                .cut(&section_camera(&s.model, 100011, view).unwrap().0, &section_camera(&s.model, 100011, view).unwrap().1, &[])
                .pick(f64::from(p.0), f64::from(p.1)),
            Some(100_002)
        );
    }

    #[test]
    fn a_plan_draws_a_grid_as_a_technical_drawing_draws_an_axis() {
        let s = house();
        let d = plan(&s.model, 100000, 800, 600);
        let dash = d
            .prims
            .iter()
            .zip(&d.owners)
            .find_map(|(p, o)| match p {
                Prim::Line { dash: Some(dash), .. } if *o == Some(100009) => Some(dash.clone()),
                _ => None,
            })
            .unwrap_or_else(|| panic!("grid 1's line"));
        // ISO 128-23 draws an axis as a long dash and a dot, never a plain dash, which reads as a hidden edge.
        assert_eq!(dash.len(), 4, "a long dash, a gap, a dot, a gap: {dash:?}");
        assert!(dash[2] < dash[0] / 4.0, "the dot is a dot, not a third dash: {dash:?}");
    }

    #[test]
    fn plans_mark_sections_and_elevations() {
        let s = cut();
        let d = plan(&s.model, 100000, 800, 600);
        assert_eq!(d.pick(d.view.px(P2(-500.0, 3000.0)), 3.0), Some(100010), "the section's line");
        let Some(Element::Elevation(e)) = s.model.elements.get(100011) else { panic!("no elevation") };
        let mid = e.start + (e.end - e.start) * 0.5;
        assert_eq!(d.pick(d.view.px(mid), 3.0), Some(100011), "the elevation's marker");
    }

    #[test]
    fn a_section_or_elevation_label_offset_moves_its_label_and_footprint() {
        let mut s = cut();
        // Without the option, both labels sit where they always did, and report no offset.
        assert_eq!(crate::commands::element_json(&s.model, 100010)["label_offset"], serde_json::json!([0.0, 0.0]));
        assert_eq!(crate::commands::element_json(&s.model, 100011)["label_offset"], serde_json::json!([0.0, 0.0]));
        let fitted = plan(&s.model, 100000, 800, 600);
        let before = draw(&s.model, 100000, fitted.view);
        let (section_before, elevation_before) =
            (text_box(&before, 100010).expect("the section's label"), text_box(&before, 100011).expect("the elevation's label"));
        let extent_before = plan_shows(&s.model, 100000);
        let max_x = |pts: &[P2]| pts.iter().map(|p| p.0).fold(f64::MIN, f64::max);
        let before_max = max_x(&extent_before);
        // Five millimetres right on paper moves each label right by that much and leaves its height alone.
        s.execute("modify", &serde_json::json!({"id": 100010, "label_offset": [5.0, 0.0]})).unwrap();
        s.execute("modify", &serde_json::json!({"id": 100011, "label_offset": [5.0, 0.0]})).unwrap();
        let after = draw(&s.model, 100000, fitted.view);
        let expected = 5.0 * sheet::DENSITY * f64::from(after.k);
        for (name, old, new) in [
            ("section", section_before, text_box(&after, 100010).expect("the section's label")),
            ("elevation", elevation_before, text_box(&after, 100011).expect("the elevation's label")),
        ] {
            let (dx, dy) = (((new[0] + new[2]) - (old[0] + old[2])) as f64 / 2.0, ((new[1] + new[3]) - (old[1] + old[3])) as f64 / 2.0);
            assert!((dx - expected).abs() < 0.5, "{name}: moved {dx} px right, expected {expected}");
            assert!(dy.abs() < 0.5, "{name}: moved {dy} px down");
        }
        // The plan's footprint grows with the label so a sheet frames and places it whole.
        let scale = scale_of(&s.model, 100000);
        let after_max = max_x(&plan_shows(&s.model, 100000));
        assert!((after_max - before_max - 5.0 * scale).abs() < 1e-6, "{before_max} to {after_max} at 1:{scale}");
        // A section made with the option keeps it; a value past the cap is refused.
        let made = s.execute("section", &serde_json::json!({"start": [-1000, 3000], "end": [9000, 3000], "label_offset": [5, 0]})).unwrap();
        assert_eq!(made["label_offset"], serde_json::json!([5.0, 0.0]));
        let e =
            s.execute("section", &serde_json::json!({"start": [-1000, 3000], "end": [9000, 3000], "label_offset": [1001, 0]})).unwrap_err();
        assert!(e.contains("label offset"), "{e}");
    }

    #[test]
    fn plans_cut_columns_draw_stairs_and_show_roofs_from_both_sides() {
        let mut s = house();
        // Walls 3 to 6, door 7, window 8, room 9, grid 10; then a column 11, a stair 12 and a roof 13.
        s.script("column {\"at\": [6000, 4000]}\nstair {\"start\": [1000, 1500], \"end\": [1000, 2500]}\nroof {}").unwrap();
        let d = plan(&s.model, 100000, 800, 600);
        let png = png(&d).unwrap();
        assert_eq!(pixel(&png, d.view.px(P2(6000.0, 4000.0))), (POCHE.0, POCHE.1, POCHE.2), "the column, cut");
        // The stair: its first treads, and its arrow up the middle.
        assert_eq!(d.pick(d.view.px(P2(1400.0, 1500.0 + 280.0)), 2.0), Some(100011), "a tread");
        // The roof overhead, dashed, from below; seen from its own level, its hips run to the corners.
        assert_eq!(d.pick(d.view.px(P2(4000.0, -600.0)), 2.0), Some(100012), "the roof's edge, overhead");
        let up = plan(&s.model, 100001, 800, 600);
        let corner = up.view.px(P2(-600.0, -600.0));
        let hip = up.view.px(P2(-600.0 + 600.0, -600.0 + 600.0));
        assert_eq!(up.pick(((corner.0 + hip.0) / 2.0, (corner.1 + hip.1) / 2.0), 2.0), Some(100012), "a hip");
    }

    #[test]
    fn sections_cut_roofs_along_their_slope() {
        let mut s = house();
        s.script("roof {}\nsection {\"start\": [4000, -2000], \"end\": [4000, 8000]}").unwrap();
        // The roof 11, the section 12 (running north, looking west): its cut of the roof at the ridge.
        let view = section_fit(&s.model, 100011, 800, 600);
        let d = section(&s.model, 100011, view);
        let ridge = 3000.0 + 3100.0 * 30f64.to_radians().tan();
        let at = view.px(P2(2000.0 + 3000.0, ridge + 100.0));
        assert_eq!(d.pick(at, 2.0), Some(100010));
        let png = section_png(&s.model, 100011, view).unwrap();
        assert_eq!(pixel(&png, at), (POCHE.0, POCHE.1, POCHE.2));
    }

    #[test]
    fn plans_draw_what_their_view_range_sees() {
        let mut s = house();
        // A low wall across the room (11), 900 mm tall; a floor (12); the roof over it all (13).
        s.script("wall {\"points\": [[1000, 4500], [5000, 4500]], \"height\": 900}\nfloor {}\nroof {}").unwrap();
        let d = plan(&s.model, 100000, 800, 600);
        let png = png(&d).unwrap();
        // Cut at 1200: the window (900 to 2400 up) is open, and the low wall below the cut is seen from
        // above, its outline thin and no poché.
        assert_eq!(pixel(&png, d.view.px(P2(8050.0, 3000.0))), (255, 255, 255), "the window's opening");
        assert_eq!(d.pick(d.view.px(P2(3000.0, 4600.0)), 2.0), Some(100010));
        assert_eq!(pixel(&png, d.view.px(P2(3000.0, 4500.0))), (255, 255, 255));
        assert!(d.owners.contains(&Some(100012)), "the roof overhead, under the level above");
        // Cut above the window's head, the wall runs solid past it; with the top under the roof's
        // eaves, the roof isn't seen.
        s.execute("modify", &serde_json::json!({"id": 100000, "view_range": {"cut": 2500, "top": 2600}})).unwrap();
        let d = plan(&s.model, 100000, 800, 600);
        assert_eq!(pixel(&png_of(&d), d.view.px(P2(8000.0, 3000.0))), (POCHE.0, POCHE.1, POCHE.2));
        assert!(!d.owners.contains(&Some(100012)));
        // From Level 2, the floor below shows once the view depth reaches down to it.
        assert!(!plan(&s.model, 100001, 800, 600).owners.contains(&Some(100011)));
        s.execute("modify", &serde_json::json!({"id": 100001, "view_range": {"depth": -3000}})).unwrap();
        assert!(plan(&s.model, 100001, 800, 600).owners.contains(&Some(100011)));
    }

    fn png_of(d: &Drawing) -> Vec<u8> {
        png(d).unwrap()
    }

    #[test]
    fn crop_regions_clip_plans_and_sections() {
        let mut s = house();
        s.execute("crop", &serde_json::json!({"view": 100000, "region": [[-1000, -1000], [4000, 4000]]})).unwrap();
        let d = plan(&s.model, 100000, 800, 600);
        assert!((d.view.cx - 1500.0).abs() < 1.0 && (d.view.cy - 1500.0).abs() < 1.0, "fitted to the crop: {:?}", d.view);
        assert!(!d.owners.contains(&Some(100003)), "the east wall lies outside");
        assert_eq!(d.pick(d.view.px(P2(3000.0, 0.0)), 2.0), Some(100002), "the south wall, up to the crop's edge");
        assert_eq!(d.pick(d.view.px(P2(5000.0, 0.0)), 2.0), None);
        // Annotation is whole or not there: the room's tag, its point on the crop's edge, keeps its name whole.
        assert!(d.owners.contains(&Some(100008)));
        let name = d.view.px(P2(4000.0 + 300.0, 3000.0));
        assert!(d.pick((name.0, name.1 - 16.0 * d.k), 3.0) == Some(100008), "the name past the crop's edge");
        // Grid 1 stops at the crop's edge, its bubble there.
        let (x, y) = d.view.px(P2(0.0, 4000.0));
        let r = bubble(&d, 100009) / 2.0;
        assert_eq!(d.pick((x + r, y - r), 2.0), Some(100009));
        // A section cropped to the ground floor's lower part: Level 2 isn't in it, and the cut wall stops.
        s.script("section {\"start\": [-1000, 3000], \"end\": [9000, 3000]}").unwrap();
        s.execute("crop", &serde_json::json!({"view": 100010, "region": [[0, -100], [5000, 2000]]})).unwrap();
        let view = section_fit(&s.model, 100010, 800, 600);
        let d = section(&s.model, 100010, view);
        assert!(!d.owners.contains(&Some(100001)) && d.owners.contains(&Some(100000)), "only the levels inside");
        let png = section_png(&s.model, 100010, view).unwrap();
        // (Beside grid 1, on the wall's centre line.)
        assert_eq!(pixel(&png, view.px(P2(950.0, 1500.0))), (POCHE.0, POCHE.1, POCHE.2), "the west wall, cut");
        assert_eq!(pixel(&png, view.px(P2(950.0, 2500.0))), (255, 255, 255), "above the crop");
    }

    #[test]
    fn notes_spot_elevations_and_dimensions_draw_in_their_views() {
        let mut s = house();
        // A note (11), a floor (12) and a spot elevation on it (13); a slanted wall (14) and an angular
        // dimension (15) between it and the south wall; a round column (16) and a radial dimension (17).
        s.script(
            r#"text {"text": "NOTE", "at": [1000, 5000]}
               floor {}
               spot {"at": [2000, 2000]}
               wall {"points": [[0, 0], [3000, 3000]], "type": "Interior - 100mm"}
               dimension {"kind": "angular", "refs": [[4000, 0], [1500, 1500]], "at": [2500, 1000]}
               column {"at": [6000, 4000], "type": "Round 300"}
               dimension {"kind": "radial", "refs": [[6150, 4000]], "at": [6800, 4800]}"#,
        )
        .unwrap();
        let d = plan(&s.model, 100000, 800, 600);
        let png = png(&d).unwrap();
        let dark = |at: (f32, f32)| {
            let (r, g, b) = pixel(&png, at);
            r < 200 && g < 200 && b < 200
        };
        // The note: its first letter's upright, just right of and below its top left corner.
        let (x, y) = d.view.px(P2(1000.0, 5000.0));
        assert_eq!(d.pick((x + 1.0, y + 6.0), 2.0), Some(100010));
        // The spot elevation's mark: a triangle standing on the point.
        let (x, y) = d.view.px(P2(2000.0, 2000.0));
        assert!(dark((x, y - 4.0)), "its triangle");
        assert_eq!(d.pick((x, y - 3.0), 2.0), Some(100012));
        // The angular dimension's arc, 1000 mm out from the corner at 45° / 2 round from east.
        let r = P2(2500.0, 1000.0).length();
        let mid = P2(22.5f64.to_radians().cos(), 22.5f64.to_radians().sin()) * r;
        assert_eq!(d.pick(d.view.px(mid), 2.0), Some(100014));
        // The radial one's line, from the column's centre toward `at`.
        let along = P2(6000.0, 4000.0) + (P2(6800.0, 4800.0) - P2(6000.0, 4000.0)) * 0.5;
        assert_eq!(d.pick(d.view.px(along), 2.0), Some(100016));
        // In a section: a spot elevation at its point, and a note.
        s.script("section {\"start\": [-1000, 3000], \"end\": [9000, 3000]}\nspot {\"at\": [3000, 2000], \"view\": 100017}\ntext {\"text\": \"N\", \"at\": [5000, 2500], \"view\": 100017}").unwrap();
        let view = section_fit(&s.model, 100017, 800, 600);
        let d = section(&s.model, 100017, view);
        let (x, y) = view.px(P2(3000.0, 2000.0));
        assert_eq!(d.pick((x, y - 3.0), 2.0), Some(100018));
        assert!(d.owners.contains(&Some(100019)));
    }

    #[test]
    fn a_spot_coordinate_draws_a_cross_and_its_north_over_its_east() {
        let mut s = house();
        s.script(r#"spot_coordinate {"at": [2000, 2000]}"#).unwrap();
        let d = plan(&s.model, 100000, 800, 600);
        let png = png(&d).unwrap();
        let (x, y) = d.view.px(P2(2000.0, 2000.0));
        let (r, g, b) = pixel(&png, (x + 3.0, y));
        assert!(r < 200 && g < 200 && b < 200, "its cross");
        assert_eq!(d.pick((x + 3.0, y), 2.0), Some(100010));
    }

    #[test]
    fn spot_elevations_read_signed_heights_in_the_project_units() {
        let text = |units, z| {
            crate::elevation_types::ElevationFormat { units: Some(units), decimals: None }.text(
                z,
                units,
                None,
                &crate::dims::Signs::default(),
            )
        };
        assert_eq!(
            [text(Units::Millimetres, 0.3), text(Units::Millimetres, 3000.0), text(Units::Millimetres, -600.0)],
            ["±0", "+3000", "-600"]
        );
        assert_eq!([text(Units::Metres, 0.0), text(Units::FeetInches, 3000.0)], ["±0.00", "+9'-10 1/8\""]);
    }

    #[test]
    fn plans_show_slope_arrows_and_shafts_and_the_holes_they_cut() {
        let mut s = house();
        // A ramp (11) rising east; an upper floor (12); a shaft (13) from Level 1 up through it.
        s.script(
            r#"floor {"boundary": [[1000, 500], [7000, 500], [7000, 2000], [1000, 2000]], "slope": 5, "arrow": [[1000, 1250], [7000, 1250]]}
               floor {"level": 100001, "boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]]}
               shaft {"boundary": [[3000, 3000], [4000, 3000], [4000, 5000], [3000, 5000]]}"#,
        )
        .unwrap();
        let d = plan(&s.model, 100000, 800, 600);
        let ramp: Vec<&Prim> = d.prims.iter().zip(&d.owners).filter(|(_, o)| **o == Some(100010)).map(|(p, _)| p).collect();
        assert!(ramp.iter().any(|p| matches!(p, Prim::Fill { color, .. } if *color == INK)), "its slope arrow's head");
        // Cut by Level 1's plan, the shaft shows its outline and a cross; from Level 2, the hole in its floor.
        assert_eq!(d.pick(d.view.px(P2(3500.0, 4000.0)), 2.0), Some(100012), "where its cross crosses");
        let up = plan(&s.model, 100001, 800, 600);
        assert!(!up.owners.contains(&Some(100012)));
        assert_eq!(up.pick(up.view.px(P2(3500.0, 3000.0)), 2.0), Some(100011), "the hole's edge");
    }

    #[test]
    fn ceiling_plans_look_up_at_ceilings_over_walls_cut_above_the_doors() {
        let mut s = house();
        // A tiled ceiling (11) in the room, its grid through its middle: 600 mm squares from (4000, 3000).
        s.script(r#"ceiling {"point": [4000, 1500], "type": "Tile 600 x 600"}"#).unwrap();
        let d = ceiling_plan(&s.model, 100000, 800, 600);
        let png = png(&d).unwrap();
        assert_eq!(pixel(&png, d.view.px(P2(2000.0, 0.0))), (POCHE.0, POCHE.1, POCHE.2), "cut at 2300 mm, over the door");
        assert_eq!(pixel(&png, d.view.px(P2(8050.0, 3000.0))), (255, 255, 255), "the window's opening, cut");
        let (r, g, b) = pixel(&png, d.view.px(P2(4000.0, 1500.0)));
        assert!(r < 200 && g < 200 && b < 200, "a grid line: {:?}", (r, g, b));
        assert_eq!(d.pick(d.view.px(P2(4300.0, 1500.0)), 2.0), None, "the middle of a tile");
        assert!(d.owners.contains(&Some(100010)) && !d.owners.contains(&Some(100008)), "the ceiling; no room tag");
        assert!(!plan(&s.model, 100000, 800, 600).owners.contains(&Some(100010)), "a floor plan looks down");
        // A section cuts it.
        s.script("section {\"start\": [-1000, 3000], \"end\": [9000, 3000]}").unwrap();
        let view = section_fit(&s.model, 100011, 800, 600);
        assert_eq!(section(&s.model, 100011, view).pick(view.px(P2(5000.0, 2610.0)), 2.0), Some(100010));
    }

    #[test]
    fn ceiling_plans_see_the_beams_over_their_cut_up_to_the_ceiling() {
        let mut s = house();
        // A ceiling at 2600 mm. Beams: one hanging below it, its bottom at 2450; one over it, its bottom at 2700; one
        // outside the room, over no ceiling, its bottom at 2700 too.
        s.script(
            r#"ceiling {"point": [4000, 1500]}
               beam {"points": [[1000, 1500], [7000, 1500]], "offset": 2450, "justify": "bottom"}
               beam {"points": [[1000, 4500], [7000, 4500]], "offset": 2700, "justify": "bottom"}
               beam {"points": [[9000, 0], [9000, 6000]], "offset": 2700, "justify": "bottom"}"#,
        )
        .unwrap();
        let beams: Vec<u64> = s.model.elements.iter().filter(|(_, e)| matches!(e, Element::Beam(_))).map(|(id, _)| *id).collect();
        let [under, over, outside] = beams[..] else { panic!("{beams:?}") };
        let d = ceiling_plan(&s.model, 100000, 800, 600);
        assert!(d.owners.contains(&Some(under)), "seen below the ceiling, in projection");
        assert!(!d.owners.contains(&Some(over)), "hidden by the ceiling under it");
        assert!(d.owners.contains(&Some(outside)), "over no ceiling, seen");
        // Its outline, not its centre line: an edge picks it, its middle doesn't.
        let half = s.model.elements.iter().find_map(|(id, e)| match e {
            Element::Beam(_) => stands(&s.model, *id, e, None, &Look::default()).map(|(o, ..)| {
                let ys = o.iter().map(|p| p.1);
                (ys.clone().fold(f64::NEG_INFINITY, f64::max) - ys.fold(f64::INFINITY, f64::min)) / 2.0
            }),
            _ => None,
        });
        let half = half.unwrap();
        assert_eq!(d.pick(d.view.px(P2(4000.0, 1500.0 + half)), 2.0), Some(under));
    }

    #[test]
    fn a_ceiling_at_the_top_of_the_view_range_hides_a_beam_lying_on_it() {
        // The view range's top is held: a ceiling there is seen, and a beam whose bottom is there too, over it, is hidden.
        let mut s = house();
        let top = s.model.plan_range(100000u64).top - s.model.elevation(s.model.guid(100000u64));
        s.script(&format!(r#"beam {{"points": [[1000, 1500], [7000, 1500]], "offset": {top}, "justify": "bottom"}}"#)).unwrap();
        let beam = s.model.elements.iter().find(|(_, e)| matches!(e, Element::Beam(_))).map(|(id, _)| *id);
        assert!(ceiling_plan(&s.model, 100000, 800, 600).owners.contains(&beam), "seen, at the top, {top} mm");
        s.script(&format!(r#"ceiling {{"point": [4000, 1500], "offset": {top}}}"#)).unwrap();
        let d = ceiling_plan(&s.model, 100000, 800, 600);
        assert!(!d.owners.contains(&beam), "hidden by the ceiling at the top, {top} mm");
    }

    #[test]
    fn plans_draw_stairs_that_turn_ramps_and_railings() {
        let mut s = house();
        // A stair (11) turning right at a landing and its railings (12, 13); a ramp (14) turning back
        // at a landing; a railing (15) along a path.
        s.script(
            r#"stair {"start": [1000, 1000], "angle": 90, "landings": [{"at": 8, "turn": -90}]}
               railing {"host": 100010}
               ramp {"start": [-6000, -3000], "angle": 0, "height": 600, "landings": [{"at": 300, "turn": 180}]}
               railing {"path": [[0, 7000], [4000, 7000]]}"#,
        )
        .unwrap();
        let d = plan(&s.model, 100000, 800, 600);
        let at = |x, y| d.view.px(P2(x, y));
        assert_eq!(d.pick(at(2340.0, 3200.0), 2.0), Some(100010), "a riser of the run past the landing");
        assert_eq!(d.pick(at(550.0, 2000.0), 1.0), Some(100011), "the left railing, in from the stair's edge");
        assert_eq!(d.pick(at(-4200.0, -3600.0), 2.0), Some(100013), "the ramp's edge");
        assert_eq!(d.pick(at(2000.0, 7000.0), 2.0), Some(100014));
        let drawn = |d: &Drawing, id, f: &dyn Fn(&Prim) -> bool| d.prims.iter().zip(&d.owners).any(|(p, o)| *o == Some(id) && f(p));
        let arrow = |p: &Prim| matches!(p, Prim::Fill { color, .. } if *color == INK);
        assert!(drawn(&d, 100010, &arrow) && drawn(&d, 100013, &arrow), "walk lines ending in arrows");
        assert!(drawn(&d, 100010, &|p| matches!(p, Prim::Line { dash: Some(_), .. })), "above the cut plane, dashed");
        let up = plan(&s.model, 100001, 800, 600);
        assert!(up.owners.contains(&Some(100010)) && !up.owners.contains(&Some(100013)), "from above: the stair, not the ramp");
    }

    #[test]
    fn the_plan_of_a_level_a_stair_passes_shows_it_going_up_and_coming_from_below() {
        let mut s = house();
        s.script(
            r#"level {"name": "Level 3", "elevation": 6000}
               stair {"start": [20000, 0], "angle": 90, "width": 1200, "top_level": "Level 3", "multistorey": true}"#,
        )
        .unwrap();
        let id = *s.model.elements.iter().find(|(_, e)| matches!(e, Element::Stair(_))).unwrap().0;
        let levels: Vec<Id> = s.model.levels().into_iter().map(|(id, _)| id).collect();
        let of = |level: Id| {
            let d = plan(&s.model, level, 800, 600);
            let mine: Vec<Prim> = d.prims.iter().zip(&d.owners).filter(|(_, o)| **o == Some(id)).map(|(p, _)| p.clone()).collect();
            let arrows = mine.iter().filter(|p| matches!(p, Prim::Fill { color, .. } if *color == INK)).count();
            let dashed = mine.iter().any(|p| matches!(p, Prim::Line { dash: Some(_), .. }));
            // The stair is in the picture: its far end, 4480 north of its foot.
            let (x, y) = d.view.px(P2(20000.0, 4400.0));
            (arrows, dashed, (0.0..800.0).contains(&x) && (0.0..600.0).contains(&y))
        };
        // Where it starts: up, the rest dashed over the cut. Where it passes: up to the break mark and down from past it,
        // nothing dashed, the storey below seen there. Where it ends: down alone.
        assert_eq!(of(levels[0]), (1, true, true));
        assert_eq!(of(levels[1]), (2, false, true));
        assert_eq!(of(levels[2]), (1, false, true));
    }

    #[test]
    fn svg_and_png_are_well_formed() {
        let s = house();
        let d = plan(&s.model, 100000, 640, 480);
        let svg = svg(&d);
        assert!(svg.starts_with("<svg") && svg.trim_end().ends_with("</svg>"), "{svg}");
        assert_eq!(svg.matches("<path").count(), d.prims.len());
        let pm = tiny_skia::Pixmap::decode_png(&png(&d).unwrap()).unwrap();
        assert_eq!((pm.width(), pm.height()), (640, 480));
    }

    /// How tall the lettering element `id` draws is, px: its tallest stroke.
    fn lettering(d: &Drawing, id: Id) -> f32 {
        (d.prims.iter().zip(&d.owners).zip(&d.parts))
            .filter(|((_, o), p)| **o == Some(id) && **p == Part::Text)
            .filter_map(|((prim, _), _)| match prim {
                Prim::Line { pts, .. } => {
                    Some(pts.iter().map(|p| p.1).fold(f32::MIN, f32::max) - pts.iter().map(|p| p.1).fold(f32::MAX, f32::min))
                }
                Prim::Fill { rings, .. } => {
                    let ys: Vec<f32> = rings.iter().flatten().map(|p| p.1).collect();
                    (!ys.is_empty()).then(|| ys.iter().copied().fold(f32::MIN, f32::max) - ys.iter().copied().fold(f32::MAX, f32::min))
                }
                _ => None,
            })
            .fold(0.0, f32::max)
    }

    /// Eight by six metres of walls built of layers, with a door (7) and a window (8).
    fn layered_house() -> Session {
        let mut s = Session::new();
        s.script(
            r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true, "type": "Exterior - 300mm"}
               door {"at": [2000, 0]}
               window {"at": [8000, 3000]}"#,
        )
        .unwrap();
        s
    }

    /// How wide the bubble element `id` draws is (its widest closed line), px.
    fn bubble(d: &Drawing, id: Id) -> f32 {
        (d.prims.iter().zip(&d.owners))
            .filter(|(_, o)| **o == Some(id))
            .filter_map(|(prim, _)| match prim {
                Prim::Line { pts, closed: true, .. } => {
                    Some(pts.iter().map(|p| p.0).fold(f32::MIN, f32::max) - pts.iter().map(|p| p.0).fold(f32::MAX, f32::min))
                }
                _ => None,
            })
            .fold(0.0, f32::max)
    }

    /// How far, px, the middle of the bubble element `id` draws is from the nearer of the line's `ends`.
    fn bubble_gap(d: &Drawing, id: Id, ends: [(f32, f32); 2]) -> f32 {
        (d.prims.iter().zip(&d.owners))
            .filter(|(_, o)| **o == Some(id))
            .filter_map(|(prim, _)| match prim {
                Prim::Line { pts, closed: true, .. } => {
                    let n = pts.len() as f32;
                    Some((pts.iter().map(|p| p.0).sum::<f32>() / n, pts.iter().map(|p| p.1).sum::<f32>() / n))
                }
                _ => None,
            })
            .flat_map(|c| ends.map(|e| (c.0 - e.0).hypot(c.1 - e.1)))
            .fold(f32::MAX, f32::min)
    }

    #[test]
    fn a_views_scale_sizes_its_annotation_as_paper_at_that_scale_holds_it() {
        let mut s = house();
        s.execute("scale", &serde_json::json!({"view": 100000, "scale": 50})).unwrap();
        // A tenth of a pixel to the mm: at 1 : 50, annotation is paper size (2.5 mm lettering at DENSITY px to the mm).
        let view = View { angle: 0.0, scale: 0.1, cx: 4000.0, cy: 3000.0, width: 1000, height: 800 };
        let grid = |s: &Session, view: View| {
            let d = draw(&s.model, 100000, view);
            (lettering(&d, 100009), bubble(&d, 100009))
        };
        let (text, ring) = grid(&s, view);
        assert!((8.0..=18.0).contains(&text) && (ring - 31.25).abs() < 2.0, "{text} {ring}");
        // The bubble stands where it did, its middle a bubble's radius, times k, past the grid's end.
        let ends = [view.px(P2(0.0, -2000.0)), view.px(P2(0.0, 8000.0))];
        assert!((bubble_gap(&draw(&s.model, 100000, view), 100009, ends) - ring / 2.0).abs() < 0.5);
        for (n, k) in [(50, 1.0), (100, 2.0), (200, 4.0), (25, 0.5)] {
            s.execute("scale", &serde_json::json!({"view": 100000, "scale": n})).unwrap();
            let (t, r) = grid(&s, view);
            assert!((t - text * k).abs() < 1.0 && (r - ring * k).abs() < 1.0, "1 : {n}: {t} {r}");
            let gap = bubble_gap(&draw(&s.model, 100000, view), 100009, ends);
            assert!((gap - ring / 2.0 * k).abs() < 0.5, "1 : {n}: the bubble grows about the grid's end: {gap}");
        }
        // Zoomed in twice, the same view's annotation is twice the size: a screen showing 1 mm as 0.2 px, at 1 : 100.
        s.execute("scale", &serde_json::json!({"view": 100000, "scale": 100})).unwrap();
        let (t, _) = grid(&s, View { scale: 0.2, ..view });
        assert!((t - text * 4.0).abs() < 2.0, "{t}");
    }

    #[test]
    fn annotation_keeps_its_size_in_the_model_however_far_in_or_out_the_view_is_zoomed() {
        let mut s = house();
        s.execute("scale", &serde_json::json!({"view": 100000, "scale": 48})).unwrap();
        s.script("section {\"start\": [-1000, 3000], \"end\": [9000, 3000]}").unwrap();
        s.execute("scale", &serde_json::json!({"view": 100010, "scale": 48})).unwrap();
        // How tall the grid's lettering and how wide its bubble are in the model, mm: from a storey a few pixels across to the
        // nearest the window zooms.
        let sizes = |zoom: f64| {
            let view = View { angle: 0.0, scale: zoom, cx: 0.0, cy: 8000.0, width: 1000, height: 800 };
            let d = draw(&s.model, 100000, view);
            [lettering(&d, 100009), bubble(&d, 100009)].map(|px| f64::from(px) / zoom)
        };
        let up = |zoom: f64| {
            let view = View { angle: 0.0, scale: zoom, cx: 5000.0, cy: 1500.0, width: 1200, height: 800 };
            f64::from(lettering(&section(&s.model, 100010, view), 100009)) / zoom
        };
        let (paper, level) = (sizes(0.1), up(0.1));
        assert!(paper.iter().all(|mm| *mm > 0.0) && level > 0.0, "{paper:?} {level}");
        for zoom in [0.002, 0.01, 1.0, 2.0, 10.0, 50.0] {
            let now = sizes(zoom);
            assert!(now.iter().zip(&paper).all(|(a, b)| (a - b).abs() < 0.01 * b), "{now:?} at {zoom} px to the mm, {paper:?} at 0.1");
            assert!((up(zoom) - level).abs() < 0.01 * level, "{} at {zoom} px to the mm in the section, {level} at 0.1", up(zoom));
        }
        // A scale or a zoom that is no number, or past any, is a size still.
        for (n, scale) in [(f64::NAN, 1.0), (48.0, f64::INFINITY), (0.0, 1.0), (1e300, 1e300), (48.0, -1.0)] {
            let k = annotation_of(n, scale);
            assert!(k.is_finite() && k > 0.0, "{k} at 1 : {n}, {scale} px to the mm");
        }
    }

    #[test]
    fn a_sections_scale_sizes_its_annotation_and_a_sheet_keeps_paper_size() {
        let mut s = house();
        s.script("section {\"start\": [-1000, 3000], \"end\": [9000, 3000]}").unwrap();
        // The section's own line, from its start, and up.
        let view = View { angle: 0.0, scale: 0.1, cx: 5000.0, cy: 1500.0, width: 1200, height: 800 };
        s.execute("scale", &serde_json::json!({"view": 100010, "scale": 50})).unwrap();
        let none = lettering(&section(&s.model, 100010, view), 100009);
        assert!((8.0..=18.0).contains(&none), "{none}");
        s.execute("scale", &serde_json::json!({"view": 100010, "scale": 100})).unwrap();
        let hundred = lettering(&section(&s.model, 100010, view), 100009);
        assert!((hundred - 2.0 * none).abs() < 1.0, "{hundred}");
        // On paper, at the viewport's scale, annotation is paper size whatever the view's own says.
        s.script("sheet {\"name\": \"Plans\"}\nplace {\"sheet\": \"A101\", \"view\": 100000, \"scale\": 100}").unwrap();
        // The sheet is 12, its viewport 13.
        let before = png(&crate::sheet::draw(&s.model, 100011).unwrap()).unwrap();
        s.execute("scale", &serde_json::json!({"view": 100000, "scale": 20})).unwrap();
        assert_eq!(png(&crate::sheet::draw(&s.model, 100011).unwrap()).unwrap(), before);
    }

    /// How many of the hatching lines (thin), then of the lines between layers, element `id` draws.
    fn layer_detail(d: &Drawing, id: Id) -> (usize, usize) {
        let lines = |wide: bool| {
            (d.prims.iter().zip(&d.owners).zip(&d.parts))
                .filter(|((prim, o), p)| {
                    **o == Some(id)
                        && **p == Part::Pattern
                        && matches!(prim, Prim::Line { width, .. } if (*width >= d.width(Pen::PROJECTION) - 1e-4) == wide)
                })
                .count()
        };
        (lines(false), lines(true))
    }

    /// How many primitives element `id` draws.
    fn drawn_by(d: &Drawing, id: Id) -> usize {
        d.owners.iter().filter(|o| **o == Some(id)).count()
    }

    #[test]
    fn a_plans_detail_level_takes_patterns_then_layers_then_symbols_away() {
        let mut s = layered_house();
        s.script(
            r#"type {"category": "floor", "name": "Tiled", "layers": [{"material": "Ceramic tile", "thickness": 20}, {"material": "Concrete", "thickness": 180}]}
               floor {"type": "Tiled"}"#,
        )
        .unwrap();
        // Walls 3 to 6, the door 7, the window 8, the floor 9; layers 100 mm wide are 20 px, wide enough for their patterns.
        let view = View { angle: 0.0, scale: 0.2, cx: 4000.0, cy: 3000.0, width: 2000, height: 1400 };
        let all = |s: &Session| {
            let d = draw(&s.model, 100000, view);
            (layer_detail(&d, 100002), drawn_by(&d, 100006), drawn_by(&d, 100007), layer_detail(&d, 100008).0)
        };
        let (fine, fine_door, fine_window, fine_floor) = all(&s);
        assert!(fine.0 > 0 && fine.1 > 0 && fine_floor > 0, "{fine:?} {fine_floor}: its patterns, and the lines between layers");
        s.execute("detail", &serde_json::json!({"view": 100000, "detail": "medium"})).unwrap();
        // The layers stay, the patterns go.
        assert_eq!(all(&s), ((0, fine.1), fine_door, fine_window, 0));
        s.execute("detail", &serde_json::json!({"view": 100000, "detail": "coarse"})).unwrap();
        let (coarse, door, window, floor) = all(&s);
        assert_eq!((coarse, floor), ((0, 0), 0), "one poché");
        assert!(door < fine_door && window < fine_window, "an opening is its gap and jambs: {door} {window}");
        assert!(door >= 3 && window >= 3, "which are still there");
        // The ceiling plan is the same level's.
        assert!(drawn_by(&ceiling_plan(&s.model, 100000, 800, 600), 100002) > 0);
    }

    /// The extremes of what `d` draws, px: left, top, right, bottom.
    fn drawn_extent(d: &Drawing) -> [f32; 4] {
        let mut e = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        let pts = d.paint_prims().flat_map(|(_, p)| match p {
            Prim::Fill { rings, .. } => rings.iter().flatten().copied().collect::<Vec<_>>(),
            Prim::Line { pts, .. } => pts.clone(),
            Prim::Image { .. } | Prim::Text { .. } => Vec::new(),
        });
        for (x, y) in pts {
            e = [e[0].min(x), e[1].min(y), e[2].max(x), e[3].max(y)];
        }
        e
    }

    #[test]
    fn a_big_scale_leaves_room_round_a_view_for_the_annotation_it_makes_big() {
        let mut s = house();
        // The section is 11, the elevation 12.
        s.script("section {\"start\": [-1000, 3000], \"end\": [9000, 3000]}\nelevation {\"facing\": \"south\"}").unwrap();
        let (w, h) = (1000, 800);
        let mut reached = Vec::new();
        for n in [10, 20, 100, 500, 5000] {
            for view in [100000, 100010, 100011] {
                s.execute("scale", &serde_json::json!({"view": view, "scale": n})).unwrap();
            }
            let (flat, ceiling) = (plan(&s.model, 100000, w, h), ceiling_plan(&s.model, 100000, w, h));
            let cut = |id| section(&s.model, id, section_fit(&s.model, id, w, h));
            for (what, d) in [("plan", flat), ("ceiling plan", ceiling), ("section", cut(11)), ("elevation", cut(12))] {
                let [l, t, r, b] = drawn_extent(&d);
                assert!(l >= 0.0 && t >= 0.0 && r <= w as f32 && b <= h as f32, "1 : {n}, {what}: {l} {t} {r} {b} in {w} x {h}");
                if what == "plan" {
                    reached.push((n, d.view.scale));
                }
            }
        }
        // The room is the annotation's, no more: a plan at 1 : 20 is as large as one at 1 : 10, whose annotation is smaller
        // than the least room, and at 1 : 500 not so small that the drawing is a dot.
        let at = |n| reached.iter().find(|(k, _)| *k == n).map(|(_, s)| *s).unwrap();
        assert_eq!(at(20), at(10));
        assert!(at(500) > at(10) / 4.0 && at(500) < at(10), "{reached:?}");
    }

    #[test]
    fn a_tools_sketch_of_annotation_is_the_size_its_view_would_draw_it() {
        let mut s = house();
        let view = View { angle: 0.0, scale: 0.1, cx: 4000.0, cy: 3000.0, width: 1000, height: 800 };
        let spot = Element::Spot(crate::model::Spot::new(s.model.guid(100000), P2(4000.0, 3000.0)));
        let text = |s: &Session| lettering(&sketch(&s.model, view, 99, &spot), 99);
        s.execute("scale", &serde_json::json!({"view": 100000, "scale": 50})).unwrap();
        let none = text(&s);
        s.execute("scale", &serde_json::json!({"view": 100000, "scale": 100})).unwrap();
        assert!((text(&s) - 2.0 * none).abs() < 1.0, "{none} {}", text(&s));
    }

    #[test]
    fn a_sections_detail_level_takes_the_same_away_of_what_it_cuts() {
        let mut s = layered_house();
        s.script("section {\"start\": [-1000, 3000], \"end\": [9000, 3000]}").unwrap();
        // The section is 9.
        let view = section_fit(&s.model, 100008, 1600, 1000);
        // Walls 6 and 4 are cut, west and east.
        let all = |s: &Session| layer_detail(&section(&s.model, 100008, view), 100005);
        let fine = all(&s);
        assert!(fine.0 > 0 && fine.1 > 0, "{fine:?}");
        s.execute("detail", &serde_json::json!({"view": "Section 1", "detail": "medium"})).unwrap();
        assert_eq!(all(&s), (0, fine.1));
        s.execute("detail", &serde_json::json!({"view": 100008, "detail": "coarse"})).unwrap();
        assert_eq!(all(&s), (0, 0));
    }

    /// The widest line wall `id` draws through `view`, px.
    fn widest(s: &Session, view: View, id: Id) -> f32 {
        let d = draw(&s.model, 100000, view);
        (d.prims.iter().zip(&d.owners))
            .filter_map(|(p, o)| match p {
                Prim::Line { width, .. } if *o == Some(id) => Some(*width),
                _ => None,
            })
            .fold(0.0, f32::max)
    }

    fn first_wall(s: &Session) -> Id {
        s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Wall(_)).then_some(*id)).unwrap()
    }

    #[test]
    fn a_line_is_its_pens_width_on_the_paper_its_view_stands_for() {
        let mut s = house();
        let wall = first_wall(&s);
        // A tenth of a pixel to the mm at 1 : 50 is 5 px to a mm of paper: a cut wall's outline, pen 10, is as wide as the
        // project's line weights say at 1 : 50.
        let view = View { angle: 0.0, scale: 0.1, cx: 4000.0, cy: 3000.0, width: 1000, height: 800 };
        s.execute("scale", &serde_json::json!({"view": 100000, "scale": 50})).unwrap();
        let at_50 = widest(&s, view, wall);
        let mm = s.model.line_weights().at(50.0).mm(Pen::CUT, false) as f32;
        assert!((at_50 - mm * 5.0).abs() < 1e-4, "{at_50}");
        // At 1 : 100 the same screen stands for half the paper, so the pen is twice the pixels; zoomed in twice, twice again.
        s.execute("scale", &serde_json::json!({"view": 100000, "scale": 100})).unwrap();
        assert!((widest(&s, view, wall) - 3.5).abs() < 1e-4, "pen 10, 0.35 mm: {}", widest(&s, view, wall));
        assert!((widest(&s, View { scale: 0.2, ..view }, wall) - 7.0).abs() < 1e-4);
        // However far in or out: a pixel to the mm is 20 times the paper (35 px), a 500th of one a 25th (0.07 px).
        assert!((widest(&s, View { scale: 1.0, ..view }, wall) - 35.0).abs() < 1e-3, "{}", widest(&s, View { scale: 1.0, ..view }, wall));
        assert!((widest(&s, View { scale: 0.002, ..view }, wall) - 0.07).abs() < 1e-5);
        // A weight overridden is a pen too.
        s.execute("graphics", &serde_json::json!({"view": 100000, "categories": {"walls": {"cut": {"weight": 13}}}})).unwrap();
        assert!((widest(&s, view, wall) - 0.7 * 5.0 * 2.0).abs() < 1e-4, "pen 13, 0.7 mm: {}", widest(&s, view, wall));
    }

    #[test]
    fn walls_of_one_material_share_one_hatch_laid_from_the_origin_whichever_way_they_run() {
        // A rectangle of hatched walls, each running its own way round: the hatch is the material's, not the wall's, so
        // every wall's lines run the same way and lie on the same lattice from the project's origin.
        let mut s = Session::new();
        s.script(
            r#"material {"name": "Hatched", "cut": "diagonal"}
               type {"category": "wall", "name": "Hatched Wall", "layers": [{"material": "Hatched", "thickness": 300}]}
               wall {"points": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]], "closed": true, "type": "Hatched Wall"}"#,
        )
        .unwrap();
        let walls: Vec<Id> = s.model.elements.iter().filter_map(|(id, e)| matches!(e, Element::Wall(_)).then_some(*id)).collect();
        assert_eq!(walls.len(), 4);
        let level = s.model.levels()[0].0;
        let view = View { angle: 0.0, scale: 0.1, cx: 3000.0, cy: 2000.0, width: 900, height: 700 };
        let d = draw(&s.model, level, view);
        let mut ways = Vec::new();
        let mut lattice = Vec::new();
        for ((p, o), part) in d.prims.iter().zip(&d.owners).zip(&d.parts) {
            let (Prim::Line { pts, .. }, Some(o), Part::Pattern) = (p, o, part) else { continue };
            if !walls.contains(o) || pts.len() != 2 {
                continue;
            }
            let (a, b) = (P2(f64::from(pts[0].0), f64::from(pts[0].1)), P2(f64::from(pts[1].0), f64::from(pts[1].1)));
            if a.dist(b) < 4.0 {
                continue;
            }
            let u = (b - a).unit();
            let u = if u.0 < 0.0 { u * -1.0 } else { u };
            ways.push((*o, u));
            // How far across the lines each lies: on one lattice, a whole number of steps from any other.
            lattice.push((*o, a.dot(u.perp())));
        }
        for w in &walls {
            assert!(ways.iter().any(|(o, _)| o == w), "wall {w} is hatched");
        }
        let (_, first) = ways[0];
        for (o, u) in &ways {
            assert!(u.dist(first) < 0.02, "wall {o}'s hatch runs {u:?}, another's {first:?}");
        }
        let gaps: Vec<f64> = lattice.iter().map(|(_, c)| *c).collect();
        let step = gaps.windows(2).map(|w| (w[1] - w[0]).abs()).filter(|g| *g > 1.0).fold(f64::INFINITY, f64::min);
        assert!(step.is_finite());
        for c in &gaps {
            let k = (c - gaps[0]) / step;
            assert!((k - k.round()).abs() < 0.05, "a line {k} steps off the others' lattice");
        }
    }

    #[test]
    fn cut_hatches_and_dashes_are_on_the_paper_and_zoom_with_it() {
        let mut s = Session::new();
        s.script(
            r#"material {"name": "Hatched", "cut": "diagonal"}
               type {"category": "wall", "name": "Hatched Wall", "layers": [{"material": "Hatched", "thickness": 500}]}
               wall {"points": [[0, 0], [4000, 0]], "type": "Hatched Wall"}
               beam {"points": [[0, 2000], [4000, 2000]], "offset": 300, "justify": "bottom"}"#,
        )
        .unwrap();
        let wall = s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Wall(_)).then_some(*id)).unwrap();
        let beam = s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Beam(_)).then_some(*id)).unwrap();
        let level = s.model.levels()[0].0;
        let at = |m: &Model, zoom: f64| draw(m, level, View { angle: 0.0, scale: zoom, cx: 2000.0, cy: 1000.0, width: 2000, height: 1600 });
        let hatch = |d: &Drawing| {
            (d.prims.iter().zip(&d.owners).zip(&d.parts))
                .filter(|((p, o), part)| **o == Some(wall) && **part == Part::Pattern && matches!(p, Prim::Line { .. }))
                .count()
        };
        let dash = |d: &Drawing| {
            (d.prims.iter().zip(&d.owners)).find_map(|(p, o)| match p {
                Prim::Line { dash: Some(dash), .. } if *o == Some(beam) => Some(dash.clone()),
                _ => None,
            })
        };
        let (near, far) = (at(&s.model, 0.2), at(&s.model, 0.1));
        // The paper zooms: as many hatch lines across the wall however near, each dash twice as long twice as near.
        assert!(hatch(&far) > 0);
        assert_eq!(hatch(&near), hatch(&far));
        let (dn, df) = (dash(&near).unwrap(), dash(&far).unwrap());
        assert!(dn.iter().zip(&df).all(|(n, f)| (n - 2.0 * f).abs() < 1e-3), "{dn:?} {df:?}");
        // An override's dash too.
        s.execute("graphics", &serde_json::json!({"view": level, "elements": {beam.to_string(): {"projection": {"dash": "dotted"}}}}))
            .unwrap();
        let (dn, df) = (dash(&at(&s.model, 0.2)).unwrap(), dash(&at(&s.model, 0.1)).unwrap());
        assert!(dn.iter().zip(&df).all(|(n, f)| (n - 2.0 * f).abs() < 1e-3), "{dn:?} {df:?}");
    }

    #[test]
    fn pen_0_is_a_hairline_at_any_scale_and_zoom_and_still_prints() {
        let mut s = house();
        let wall = first_wall(&s);
        s.execute("graphics", &serde_json::json!({"view": 100000, "categories": {"walls": {"cut": {"weight": 0}}}})).unwrap();
        for (n, zoom) in [(50, 0.1), (200, 0.1), (100, 0.5)] {
            s.execute("scale", &serde_json::json!({"view": 100000, "scale": n})).unwrap();
            let view = View { angle: 0.0, scale: zoom, cx: 4000.0, cy: 3000.0, width: 1000, height: 800 };
            assert_eq!(widest(&s, view, wall), 0.0, "1 : {n} at {zoom}");
        }
        // Width 0 is the thinnest line the device draws: the PNG draws it, the SVG a pixel that zooming doesn't widen, the
        // PDF its own hairline (`0 w`).
        let view = View { angle: 0.0, scale: 0.1, cx: 4000.0, cy: 3000.0, width: 1000, height: 800 };
        let d = draw(&s.model, 100000, view);
        let img = tiny_skia::Pixmap::decode_png(&png(&d).unwrap()).unwrap();
        // The north wall, 200 mm thick on its axis: its outside face.
        let (x, y) = view.px(P2(5000.0, 6100.0));
        let dark = (y as u32 - 3..y as u32 + 3).filter_map(|y| img.pixel(x as u32, y)).filter(|c| c.red() < 128).count();
        assert!(dark >= 1, "the wall's outside face is drawn");
        assert!(svg(&d).contains(r#"stroke-width="1" vector-effect="non-scaling-stroke""#));
        assert!(crate::pdf::contents(&d, P2(200.0, 160.0)).0.contains(" 0 w "));
    }

    #[test]
    fn a_view_always_has_a_scale_and_one_without_its_own_is_at_1_100() {
        let mut s = house();
        let view = View { angle: 0.0, scale: 0.1, cx: 4000.0, cy: 3000.0, width: 1000, height: 800 };
        let none = png(&draw(&s.model, 100000, view)).unwrap();
        assert_eq!(s.execute("scale", &serde_json::json!({"view": 100000})).unwrap()["scale"], 100.0);
        s.execute("scale", &serde_json::json!({"view": 100000, "scale": 100})).unwrap();
        assert_eq!(png(&draw(&s.model, 100000, view)).unwrap(), none);
        let e = s.execute("scale", &serde_json::json!({"view": 100000, "scale": null})).unwrap_err();
        assert!(e.contains("always has a scale"), "{e}");
    }

    #[test]
    fn a_cut_walls_outline_is_inked_over_its_poche_and_not_across_its_joins() {
        let s = house();
        // At 1 : 100 a cut outline (pen 10, 0.35 mm on paper) is 35 mm of the model wide; at a fifth of a pixel to the mm, 7 px.
        let view = View { angle: 0.0, scale: 0.2, cx: 6000.0, cy: 1000.0, width: 1000, height: 800 };
        let d = draw(&s.model, 100000, view);
        let png = png(&d).unwrap();
        // Two pixels inside the south wall's outer face (its axis on y = 0, 200 mm thick): the outline, whole.
        assert_eq!(pixel(&png, view.px(P2(6000.0, -90.0))), (INK.0, INK.1, INK.2), "the outline over the poché");
        assert_eq!(pixel(&png, view.px(P2(6000.0, 90.0))), (INK.0, INK.1, INK.2), "and on its inner face");
        // Where two walls meet at a corner, the mitre between them is poché, no line.
        assert_eq!(pixel(&png, view.px(P2(8000.0, 0.0))), (POCHE.0, POCHE.1, POCHE.2));
        assert_eq!(pixel(&png, view.px(P2(8040.0, 40.0))), (POCHE.0, POCHE.1, POCHE.2));
    }

    #[test]
    fn lettering_turns_its_corners_round_while_a_pens_lines_turn_them_square() {
        let view = View { angle: 0.0, scale: 1.0, cx: 0.0, cy: 0.0, width: 400, height: 200 };
        let mut d = Drawing::new(view);
        d.text("VW", (200.0, 100.0), 80.0, INK);
        d.line(&[P2(-150.0, 0.0), P2(-100.0, 50.0), P2(-50.0, 0.0)], Pen::MEDIUM, INK, false);
        let svg = svg(&d);
        let joins: Vec<&str> = svg.split("stroke-linejoin=\"").skip(1).filter_map(|s| s.split('"').next()).collect();
        assert_eq!(joins.last(), Some(&"miter"), "the pen's line");
        assert!(joins.len() > 2 && joins[..joins.len() - 1].iter().all(|j| *j == "round"), "{joins:?}");
        let (pdf, _) = crate::pdf::contents(&d, P2(100.0, 50.0));
        // Round is ` 1 j`; mitred is the PDF's own join, so it is said by saying none.
        let strokes: Vec<&str> = pdf.lines().filter(|l| l.contains(" RG ")).collect();
        assert!(strokes.len() > 2 && strokes[..strokes.len() - 1].iter().all(|l| l.contains(" 1 j ")), "{pdf}");
        assert!(strokes.last().is_some_and(|l| !l.contains(" j ")), "{pdf}");
    }

    #[test]
    fn a_wall_on_its_own_is_inked_all_round_as_one_closed_line_square_at_every_corner() {
        let mut s = Session::new();
        s.script(r#"wall {"points": [[0, 0], [4000, 0]]}"#).unwrap();
        // Half a pixel to the mm: the outline, 35 mm of the model wide at 1 : 100, reaches 17.5 mm past each corner, so 15 mm
        // out each way is ink at a square corner and paper at a round one (21 mm from it).
        let view = View { angle: 0.0, scale: 0.5, cx: 2000.0, cy: 0.0, width: 2400, height: 400 };
        let d = draw(&s.model, 100000, view);
        let cut: Vec<bool> = d
            .prims
            .iter()
            .zip(&d.parts)
            .filter_map(|(p, part)| match p {
                Prim::Line { closed, .. } if *part == Part::Cut => Some(*closed),
                _ => None,
            })
            .collect();
        assert_eq!(cut, [true], "one closed line, no ends");
        let png = png(&d).unwrap();
        for (x, y) in [(-15.0, -115.0), (4015.0, -115.0), (4015.0, 115.0), (-15.0, 115.0)] {
            assert_eq!(pixel(&png, view.px(P2(x, y))), (INK.0, INK.1, INK.2), "the corner by ({x}, {y}), square");
        }
    }

    #[test]
    fn where_two_walls_cut_outlines_meet_at_a_corner_they_join_square_with_no_notch() {
        let s = house();
        // The house's south-east corner: the south wall's axis on y = 0, the east's on x = 8000, both 200 mm thick, so the
        // outer corner is at (8100, -100). The outline, 35 mm of the model wide at 1 : 100, reaches 17.5 mm past it each way,
        // a square corner: 15 mm out each way is inside that square, outside a rounded one (21 mm from the corner, past its
        // 17.5 mm radius). Half a pixel to the mm, to see it.
        let view = View { angle: 0.0, scale: 0.5, cx: 8000.0, cy: 0.0, width: 1000, height: 800 };
        let d = draw(&s.model, 100000, view);
        let png = png(&d).unwrap();
        assert_eq!(pixel(&png, view.px(P2(8115.0, -115.0))), (INK.0, INK.1, INK.2), "the outer corner, square");
        // Each wall's run goes on round the corner into the other's: one line, joined, not two ends meeting.
        let corner = view.px(P2(8100.0, -100.0));
        let through = d.prims.iter().zip(&d.parts).any(|(p, part)| match p {
            Prim::Line { pts, .. } if *part == Part::Cut => {
                pts.len() > 2 && pts[1..pts.len() - 1].iter().any(|q| (q.0 - corner.0).abs() < 0.01 && (q.1 - corner.1).abs() < 0.01)
            }
            _ => false,
        });
        assert!(through, "a run turns the corner");
    }

    /// The text a drawing letters for element `id`: how many strokes of lettering it owns.
    fn lettered_by(d: &Drawing, id: Id) -> usize {
        d.owners.iter().zip(&d.parts).filter(|(o, p)| **o == Some(id) && **p == Part::Text).count()
    }

    /// F4: a reference plane with a name prints it in plan, beyond its end, as Revit's does; one without prints nothing.
    #[test]
    fn a_named_reference_plane_prints_its_name_in_plan() {
        let mut s = house();
        let id = |v: serde_json::Value| v["id"].as_u64().unwrap();
        let named =
            id(s.execute("reference_plane", &serde_json::json!({"name": "Axis", "start": [2000, -1000], "end": [2000, 7000]})).unwrap());
        let bare = id(s.execute("reference_plane", &serde_json::json!({"start": [5000, -1000], "end": [5000, 7000]})).unwrap());
        let level = s.model.levels()[0].0;
        let d = plan(&s.model, level, 800, 600);
        assert!(lettered_by(&d, named) > 0, "its name is lettered");
        assert_eq!(lettered_by(&d, bare), 0, "an unnamed one letters nothing");
        assert!(drawn_by(&d, bare) > 0, "and is still drawn");
    }

    /// A window letters a section's name itself, over its canvas, as it does a plan's: the drawing it paints has none, and an
    /// image of the section keeps it.
    #[test]
    fn a_section_drawn_for_a_window_leaves_its_name_to_the_window() {
        let mut s = house();
        let id = s.execute("section", &serde_json::json!({"start": [-1000, 3000], "end": [9000, 3000]})).unwrap()["id"].as_u64().unwrap();
        let view = section_fit(&s.model, id, 800, 600);
        let titled = section(&s.model, id, view);
        let work = SectionWork::new_for_view(&s.model, id);
        let window = SectionOverlay::new(&s.model, &work, id, view).draw(&s.model, None);
        let name = s.model.section_geometry(id).unwrap().name.clone();
        let mut lettered = Drawing::new(view);
        lettered.text_turned(&name, (0.0, 0.0), 16.0, 0.0, INK);
        assert!(!lettered.prims.is_empty());
        assert_eq!(titled.prims.len(), window.prims.len() + lettered.prims.len(), "the window's has all but the name");
    }

    /// The box the lettering element `id` owns in `d` covers, in pixels: `[left, top, right, bottom]`.
    fn lettering_box(d: &Drawing, id: Id) -> [f32; 4] {
        let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for (prim, _) in d.prims.iter().zip(d.owners.iter().zip(&d.parts)).filter(|(_, (o, p))| **o == Some(id) && **p == Part::Text) {
            if let Prim::Line { pts, .. } = prim {
                for &(x, y) in pts {
                    b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
                }
            }
        }
        assert!(b[0] <= b[2], "{id} letters something");
        b
    }

    fn apart(a: [f32; 4], b: [f32; 4]) -> bool {
        a[2] < b[0] || b[2] < a[0] || a[3] < b[1] || b[3] < a[1]
    }

    /// Two named reference planes 100 mm apart, in plan and in a section across them: their names would lie on each other by
    /// the ends they share, so the second is lettered by its other end, the first where it goes alone.
    #[test]
    fn the_names_of_two_planes_close_together_do_not_overlap() {
        let mut s = house();
        let id = |v: serde_json::Value| v["id"].as_u64().unwrap();
        let mut plane = |name: &str, x: f64| {
            id(s.execute("reference_plane", &serde_json::json!({"name": name, "start": [x, -1000], "end": [x, 7000]})).unwrap())
        };
        let (first, second) = (plane("Center (Left/Right)", 2000.0), plane("Edge", 2100.0));
        let level = s.model.levels()[0].0;
        let d = plan(&s.model, level, 800, 600);
        let (a, b) = (lettering_box(&d, first), lettering_box(&d, second));
        assert!(apart(a, b), "in plan: {a:?} and {b:?}");
        // The first by its end (the top, 7000), the second by its start, at the bottom.
        let (top, bottom) = (d.view.px(P2(2000.0, 7000.0)).1, d.view.px(P2(2000.0, -1000.0)).1);
        assert!(a[3] < top && b[1] > bottom, "the first above its end, the second below its start: {a:?} {b:?}");
        // Alone, the first is lettered as it was.
        let mut alone = house();
        alone
            .execute("reference_plane", &serde_json::json!({"name": "Center (Left/Right)", "start": [2000, -1000], "end": [2000, 7000]}))
            .unwrap();
        let only = alone.model.elements.iter().find_map(|(i, e)| matches!(e, Element::RefPlane(_)).then_some(*i)).unwrap();
        assert_eq!(lettering_box(&plan(&alone.model, level, 800, 600), only), a, "a plane alone is named where it was");
        // A section across both: their traces upright, their names inside the frame, apart.
        let cut = id(s.execute("section", &serde_json::json!({"start": [-1000, 1500], "end": [9000, 1500]})).unwrap());
        let d = section(&s.model, cut, section_fit(&s.model, cut, 800, 600));
        let (a, b) = (lettering_box(&d, first), lettering_box(&d, second));
        assert!(apart(a, b), "in the section: {a:?} and {b:?}");
        assert!(named_by_its_own_trace(&d, first) && named_by_its_own_trace(&d, second), "each by its own trace");
        assert!(a[1] >= 0.0 && b[3] <= d.view.height as f32 && b[1] > a[3], "the first at the top, the second at the bottom");
    }

    /// Whether the name element `id` letters in `d` touches its own trace: its box within the gap a name keeps from its
    /// trace's end (6 px of annotation) of the dashed line it draws.
    fn named_by_its_own_trace(d: &Drawing, id: Id) -> bool {
        let r = lettering_box(d, id);
        let tol = 6.0 * d.k + 1.5;
        let traces: Vec<&Vec<(f32, f32)>> = d
            .prims
            .iter()
            .zip(&d.owners)
            .filter_map(|(p, o)| match p {
                Prim::Line { pts, dash: Some(_), .. } if *o == Some(id) => Some(pts),
                _ => None,
            })
            .collect();
        traces.iter().flat_map(|pts| pts.windows(2)).any(|w| {
            (0..=400).any(|i| {
                let t = i as f32 / 400.0;
                let (x, y) = (w[0].0 + (w[1].0 - w[0].0) * t, w[0].1 + (w[1].1 - w[0].1) * t);
                let dx = (r[0] - x).max(x - r[2]).max(0.0);
                let dy = (r[1] - y).max(y - r[3]).max(0.0);
                dx.hypot(dy) <= tol
            })
        })
    }

    /// Four named planes 100 mm apart, in plan and in a section: every name clear of the others and touching its own trace,
    /// so none can be read as its neighbour's.
    #[test]
    fn crowded_plane_names_stay_clear_and_by_their_own_traces() {
        let mut s = house();
        let id = |v: serde_json::Value| v["id"].as_u64().unwrap();
        let mut planes = Vec::new();
        for (k, name) in ["Center (Left/Right)", "Edge", "Near", "Inner Face"].iter().enumerate() {
            let x = 2000.0 + 100.0 * k as f64;
            planes
                .push(id(s.execute("reference_plane", &serde_json::json!({"name": name, "start": [x, -1000], "end": [x, 7000]})).unwrap()));
        }
        let level = s.model.levels()[0].0;
        let cut = id(s.execute("section", &serde_json::json!({"start": [-1000, 1500], "end": [9000, 1500]})).unwrap());
        for (what, d) in
            [("plan", plan(&s.model, level, 800, 600)), ("section", section(&s.model, cut, section_fit(&s.model, cut, 800, 600)))]
        {
            for (i, a) in planes.iter().enumerate() {
                assert!(named_by_its_own_trace(&d, *a), "{what}: plane {i}'s name by its own trace: {:?}", lettering_box(&d, *a));
                for b in &planes[i + 1..] {
                    assert!(apart(lettering_box(&d, *a), lettering_box(&d, *b)), "{what}: names {a} and {b} apart");
                }
            }
        }
    }

    /// F4: a section or an elevation draws each reference plane square to it as Revit's do: its trace, dashed in the reference
    /// planes' green, with its name; one it looks straight at (parallel to it) is not drawn.
    #[test]
    fn a_section_draws_the_reference_planes_square_to_it() {
        let mut s = house();
        let id = |v: serde_json::Value| v["id"].as_u64().unwrap();
        let across =
            id(s.execute("reference_plane", &serde_json::json!({"name": "Across", "start": [3000, -2000], "end": [3000, 8000]})).unwrap());
        let level = id(s
            .execute("reference_plane", &serde_json::json!({"name": "Sill", "start": [0, 0, 900], "end": [8000, 0, 900], "up": [0, 1, 0]}))
            .unwrap());
        let parallel =
            id(s.execute("reference_plane", &serde_json::json!({"name": "Along", "start": [0, 3000], "end": [8000, 3000]})).unwrap());
        let cut = id(s.execute("section", &serde_json::json!({"start": [-1000, 1500], "end": [9000, 1500]})).unwrap());
        let d = section(&s.model, cut, section_fit(&s.model, cut, 800, 600));
        let dashed_green = |p: Id| {
            d.prims
                .iter()
                .zip(&d.owners)
                .any(|(prim, o)| *o == Some(p) && matches!(prim, Prim::Line { dash: Some(_), color, .. } if *color == REFERENCE_PLANE))
        };
        assert!(dashed_green(across), "an upright plane across the section: its trace, upright");
        assert!(dashed_green(level), "a level plane: its trace, level, at its height");
        assert!(lettered_by(&d, across) > 0 && lettered_by(&d, level) > 0, "each named");
        assert_eq!(drawn_by(&d, parallel), 0, "a plane the section looks straight at has no trace in it");
        // The upright one's trace stands at its place along the line, 4000 from its start.
        let x = d.view.px(P2(4000.0, 0.0)).0;
        let upright = d.prims.iter().zip(&d.owners).any(|(prim, o)| {
            *o == Some(across)
                && matches!(prim, Prim::Line { pts, dash: Some(_), .. } if pts.len() == 2 && (pts[0].0 - x).abs() < 1.0 && (pts[1].0 - x).abs() < 1.0)
        });
        assert!(upright, "upright, 4000 along");
    }

    /// A grid's chain (F4): lengths scale with the paper, and its dot never falls below 2 px.
    #[test]
    fn a_grid_dash_scales_with_the_paper_and_keeps_its_dot_visible() {
        let chain = crate::lines::LinePattern(vec![
            crate::lines::Segment::Dash(12.7),
            crate::lines::Segment::Space(3.2),
            crate::lines::Segment::Dot,
            crate::lines::Segment::Space(3.2),
        ]);
        let big = grid_dash(&chain, 5.0).expect("dashed");
        assert!((big[0] - 63.5).abs() < 1e-3 && (big[1] - 16.0).abs() < 1e-3, "{big:?}");
        assert!(big[2] >= 2.0, "the dot survives: {big:?}");
        let small = grid_dash(&chain, 2.5).expect("dashed");
        assert!((small[0] - 31.75).abs() < 1e-3 && small[2] >= 2.0, "{small:?}");
        // A pattern too fine to see draws solid, as any line's does.
        assert_eq!(
            grid_dash(&crate::lines::LinePattern(vec![crate::lines::Segment::Dash(0.1), crate::lines::Segment::Space(0.05)]), 1.0),
            None
        );
    }
}
