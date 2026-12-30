//! Analysis colours: a view's ground coloured by its elevation, its slope or its aspect, or by what grading cuts and
//! fills, in bands, with a legend ([the site](../../../../docs/areas/site.md#analysis-colours)). The colours are exact:
//! a top is flat pieces, so a piece is cut where its plane crosses a band's edge, never averaged.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::geom::{self, P2};
use crate::ids::Guid;
use crate::model::{Element, Id, MAX_COORD, Model};
use crate::site::topo::Piece;

/// A legend's category when it lists a view's analysis bands.
pub const LEGEND: &str = "surface_analysis";
/// The most bands an analysis has, and the most elements it names.
pub const MAX_BANDS: usize = 64;
pub const MAX_IDS: usize = 1000;
/// The bands made when none is given.
const OWN: usize = 6;
/// How far a graded ground must stand off the one it was graded from to count as cut or fill, mm: under it the ground
/// is unchanged, and not coloured.
pub const UNCHANGED: f64 = 1.0;

/// What the ground is coloured by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Its height in the project, mm.
    Elevation,
    /// Its slope, percent.
    Slope,
    /// The compass bearing of the way down, degrees clockwise from project north.
    Aspect,
    /// A graded region's height over the ground it was graded from, mm: under 0 cut, over 0 fill.
    Cutfill,
}

impl Kind {
    pub fn named(self) -> &'static str {
        match self {
            Kind::Elevation => "elevation",
            Kind::Slope => "slope",
            Kind::Aspect => "aspect",
            Kind::Cutfill => "cutfill",
        }
    }

    /// What a legend of it is headed.
    pub fn title(self) -> &'static str {
        match self {
            Kind::Elevation => bimcraft_i18n::msg!("Elevation"),
            Kind::Slope => bimcraft_i18n::msg!("Slope"),
            Kind::Aspect => bimcraft_i18n::msg!("Aspect"),
            Kind::Cutfill => bimcraft_i18n::msg!("Cut and Fill"),
        }
    }
}

/// A band: values from `from` up to `to` (an aspect band whose `from` is over its `to` runs through north), in `color`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Band {
    pub from: f64,
    pub to: f64,
    pub color: [u8; 3],
}

/// A view's analysis colours.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SurfaceAnalysis {
    pub kind: Kind,
    /// The bands; none, six equal ones over what the analysed ground ranges through (eight sectors for an aspect).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bands: Vec<Band>,
    /// The toposolids and toposurfaces coloured; none, every one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ids: Vec<Guid>,
}

impl SurfaceAnalysis {
    /// An error saying what to fix, unless these are bands and elements an analysis may have.
    pub fn check(&self, m: &Model) -> Result<(), String> {
        if self.bands.len() > MAX_BANDS {
            return Err(format!("surface analysis: {} bands, more than {MAX_BANDS}", self.bands.len()));
        }
        if self.ids.len() > MAX_IDS {
            return Err(format!("surface analysis: it names {} elements, more than {MAX_IDS}", self.ids.len()));
        }
        for (i, b) in self.bands.iter().enumerate() {
            let fine = b.from.is_finite() && b.to.is_finite() && b.from.abs() <= MAX_COORD && b.to.abs() <= MAX_COORD;
            let wraps = self.kind == Kind::Aspect && b.from > b.to;
            if !fine || (b.from >= b.to && !wraps) {
                return Err(format!("surface analysis: band {i} runs from {} to {}: `from` is under `to`", b.from, b.to));
            }
            if self.kind == Kind::Aspect && !((0.0..=360.0).contains(&b.from) && (0.0..=360.0).contains(&b.to)) {
                return Err(format!("surface analysis: band {i} of an aspect is in degrees, 0 to 360, not {} to {}", b.from, b.to));
            }
        }
        // One it named that is gone is no error: it is passed over, so deleting a ground never fails on a view's colours.
        for g in &self.ids {
            match m.elements.id(*g).and_then(|id| m.elements.get(id)) {
                Some(Element::Toposolid(_) | Element::Toposurface(_)) | None => {}
                Some(e) => return Err(format!("surface analysis: it colours toposolids and toposurfaces, not a {}", e.category())),
            }
        }
        Ok(())
    }

    /// The elements it colours: those it names, or every toposolid and toposurface.
    pub fn elements(&self, m: &Model) -> Vec<Id> {
        if !self.ids.is_empty() {
            return self.ids.iter().filter_map(|g| m.elements.id(*g)).collect();
        }
        m.elements.iter().filter(|(_, e)| matches!(e, Element::Toposolid(_) | Element::Toposurface(_))).map(|(id, _)| *id).collect()
    }

    /// Whether it colours element `id`.
    pub fn colours(&self, m: &Model, id: Id) -> bool {
        self.ids.is_empty() || self.ids.contains(&m.guid(id))
    }

    /// The bands in force: its own, or the ones made for what it colours.
    pub fn bands(&self, m: &Model) -> Vec<Band> {
        if !self.bands.is_empty() {
            return self.bands.clone();
        }
        own_bands(self.kind, range(m, self))
    }
}

const ELEVATION: [[u8; 3]; OWN] = [[58, 125, 68], [140, 176, 92], [222, 214, 138], [200, 160, 100], [150, 110, 80], [236, 236, 236]];
const SLOPE: [[u8; 3]; OWN] = [[90, 170, 90], [160, 200, 90], [230, 220, 90], [240, 170, 70], [225, 110, 60], [190, 50, 50]];
const ASPECT: [[u8; 3]; 8] =
    [[70, 110, 200], [90, 170, 200], [90, 190, 120], [170, 200, 80], [235, 205, 70], [240, 150, 60], [220, 90, 80], [160, 90, 180]];
const CUTFILL: [[u8; 3]; OWN] = [[170, 40, 40], [215, 95, 80], [245, 180, 160], [170, 200, 240], [90, 140, 215], [40, 80, 170]];

/// A step a person would choose near `x`: 1, 2 or 5 times a power of ten.
fn round_up(x: f64) -> f64 {
    if !(x.is_finite() && x > 0.0) {
        return 1.0;
    }
    let power = 10f64.powf(x.log10().floor());
    [1.0, 2.0, 5.0, 10.0].into_iter().map(|k| k * power).find(|s| *s >= x - 1e-9).unwrap_or(10.0 * power)
}

/// The bands made for a ground that ranges from `lo` to `hi`.
pub fn own_bands(kind: Kind, (lo, hi): (f64, f64)) -> Vec<Band> {
    let (lo, hi) = if lo.is_finite() && hi.is_finite() && hi > lo { (lo, hi) } else { (0.0, 1.0) };
    match kind {
        // Eight sectors of the compass, north's through 0.
        Kind::Aspect => (0..8)
            .map(|k| {
                let mid = 45.0 * f64::from(k);
                Band { from: (mid - 22.5 + 360.0) % 360.0, to: mid + 22.5, color: ASPECT[k as usize] }
            })
            .collect(),
        // Three of cut and three of fill, as deep either way as the deeper.
        Kind::Cutfill => {
            let step = round_up(lo.abs().max(hi.abs()) / 3.0);
            (0..OWN).map(|k| Band { from: (k as f64 - 3.0) * step, to: (k as f64 - 2.0) * step, color: CUTFILL[k] }).collect()
        }
        Kind::Elevation | Kind::Slope => {
            let step = round_up((hi - lo) / OWN as f64);
            let start = if kind == Kind::Slope { 0.0 } else { (lo / step).floor() * step };
            let colors = if kind == Kind::Slope { SLOPE } else { ELEVATION };
            (0..OWN).map(|k| Band { from: start + k as f64 * step, to: start + (k + 1) as f64 * step, color: colors[k] }).collect()
        }
    }
}

/// The top of element `id` as it is coloured: a toposolid's own (a sub-division is coloured as itself), a toposurface's.
fn top(m: &Model, id: Id) -> Vec<Piece> {
    match m.elements.get(id) {
        Some(Element::Toposolid(t)) => crate::site::topo::top(m, t).to_vec(),
        Some(Element::Toposurface(t)) => m.toposurface_kept(t).pieces.clone(),
        _ => Vec::new(),
    }
}

/// The ground element `id` was graded from, where it is a graded region (or a sub-division of one): that ground's top
/// with its sub-divisions'.
fn existing(m: &Model, id: Id) -> Option<Vec<Piece>> {
    let Some(Element::Toposolid(t)) = m.elements.get(id) else { return None };
    let host = match t.host.and_then(|h| m.elements.id(h)).and_then(|h| m.elements.get(h)) {
        Some(Element::Toposolid(h)) => h,
        _ => t,
    };
    let from = host.graded_from.and_then(|g| m.elements.id(g))?;
    match m.elements.get(from) {
        Some(Element::Toposolid(e)) => Some(crate::site::cutfill::ground(m, e)),
        _ => None,
    }
}

/// A piece's slope, percent, and the compass bearing of the way down it (none on the level).
fn fall((_, plane): &Piece) -> (f64, Option<f64>) {
    let slope = plane.g.0.hypot(plane.g.1);
    let bearing = (slope > 1e-9).then(|| {
        let b = (-plane.g.0).atan2(-plane.g.1).to_degrees();
        if b < 0.0 { b + 360.0 } else { b }
    });
    (slope * 100.0, bearing)
}

/// `piece` where it lies over each piece of `under`, with how far over it stands: a ring and the plane of the
/// difference.
fn over(piece: &Piece, under: &[Piece], index: &crate::site::toposurface::Index) -> Vec<(Vec<P2>, crate::walls::Plane)> {
    let (ring, plane) = piece;
    let wide = (P2(f64::INFINITY, f64::INFINITY), P2(f64::NEG_INFINITY, f64::NEG_INFINITY));
    let (lo, hi) = ring.iter().fold(wide, |(lo, hi), q| (P2(lo.0.min(q.0), lo.1.min(q.1)), P2(hi.0.max(q.0), hi.1.max(q.1))));
    let mut out = Vec::new();
    for k in index.near(lo, hi) {
        let Some((other, low)) = under.get(k as usize) else { continue };
        // Inside the other piece: on the inner side of each of its edges, whichever way round it runs.
        let turn = if geom::area(other) < 0.0 { -1.0 } else { 1.0 };
        let mut part = ring.clone();
        for (a, b) in geom::ring_edges(other) {
            part = geom::clip(&part, |q| turn * ((b.0 - a.0) * (q.1 - a.1) - (b.1 - a.1) * (q.0 - a.0)));
            if part.len() < 3 {
                break;
            }
        }
        if part.len() >= 3 && geom::area(&part).abs() > 1e-3 {
            let delta = crate::walls::Plane { z: plane.z - low.z, g: plane.g - low.g };
            out.push((part, delta));
        }
    }
    out
}

/// What the ground it colours ranges through: heights, slopes, or cut and fill.
pub fn range(m: &Model, a: &SurfaceAnalysis) -> (f64, f64) {
    let mut span = (f64::INFINITY, f64::NEG_INFINITY);
    let mut take = |v: f64| {
        if v.is_finite() {
            span = (span.0.min(v), span.1.max(v));
        }
    };
    for id in a.elements(m) {
        let pieces = top(m, id);
        match a.kind {
            Kind::Elevation => pieces.iter().flat_map(|(ring, plane)| ring.iter().map(move |q| plane.at(*q))).for_each(&mut take),
            Kind::Slope => pieces.iter().map(|p| fall(p).0).chain([0.0]).for_each(&mut take),
            Kind::Aspect => {}
            Kind::Cutfill => {
                let Some(under) = existing(m, id) else { continue };
                let index = crate::site::toposurface::Index::of(&under);
                for piece in &pieces {
                    for (ring, delta) in over(piece, &under, &index) {
                        ring.iter().map(|q| delta.at(*q)).for_each(&mut take);
                    }
                }
            }
        }
    }
    span
}

/// Element `id`'s top in its bands' colours: each part a ring in space, counter-clockwise from above, and its colour.
/// What lies in no band is not coloured.
pub fn fills(m: &Model, a: &SurfaceAnalysis, bands: &[Band], id: Id) -> Vec<(Vec<[f64; 3]>, [u8; 3])> {
    let pieces = top(m, id);
    let mut out = Vec::new();
    let last = bands.len().saturating_sub(1);
    // A value's band: from its `from` up to its `to`, the last one's `to` included.
    let holds = |k: usize, b: &Band, v: f64| {
        if b.from > b.to { v >= b.from || v < b.to } else { v >= b.from && (v < b.to || (k == last && v <= b.to)) }
    };
    let lifted = |ring: &[P2], plane: &crate::walls::Plane| ring.iter().map(|q| [q.0, q.1, plane.at(*q)]).collect::<Vec<[f64; 3]>>();
    // A ring cut to where `value` lies in each band it reaches.
    let banded = |ring: &[P2], value: &crate::walls::Plane, top: &crate::walls::Plane, out: &mut Vec<(Vec<[f64; 3]>, [u8; 3])>| {
        let (lo, hi) = ring.iter().map(|q| value.at(*q)).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)));
        for b in bands.iter().filter(|b| b.from <= hi && b.to >= lo) {
            let part = geom::clip(&geom::clip(ring, |q| value.at(q) - b.from), |q| b.to - value.at(q));
            if part.len() >= 3 && geom::area(&part).abs() > 1e-3 {
                out.push((lifted(&part, top), b.color));
            }
        }
    };
    match a.kind {
        Kind::Elevation => {
            for (ring, plane) in &pieces {
                banded(ring, plane, plane, &mut out);
            }
        }
        Kind::Slope | Kind::Aspect => {
            for piece in &pieces {
                let (slope, bearing) = fall(piece);
                let value = if a.kind == Kind::Slope { Some(slope) } else { bearing };
                if let Some(b) = value.and_then(|v| bands.iter().enumerate().find(|(k, b)| holds(*k, b, v)).map(|(_, b)| b)) {
                    out.push((lifted(&piece.0, &piece.1), b.color));
                }
            }
        }
        Kind::Cutfill => {
            let Some(under) = existing(m, id) else { return out };
            let index = crate::site::toposurface::Index::of(&under);
            for piece in &pieces {
                for (ring, delta) in over(piece, &under, &index) {
                    // Where the ground is as it was, it is neither cut nor fill: a band is drawn from a millimetre off.
                    for b in bands.iter() {
                        let (from, to) = match (b.from, b.to) {
                            (from, to) if to <= 0.0 => (from, to.min(-UNCHANGED)),
                            (from, to) if from >= 0.0 => (from.max(UNCHANGED), to),
                            other => other,
                        };
                        let part = geom::clip(&geom::clip(&ring, |q| delta.at(q) - from), |q| to - delta.at(q));
                        if from < to && part.len() >= 3 && geom::area(&part).abs() > 1e-3 {
                            out.push((lifted(&part, &piece.1), b.color));
                        }
                    }
                }
            }
        }
    }
    out
}

/// [`fills`] gathered by colour, in plan: every part of one colour as one filled shape, so no seam shows between two
/// parts that share an edge.
pub fn fills_in_plan(m: &Model, a: &SurfaceAnalysis, bands: &[Band], id: Id) -> Vec<([u8; 3], Vec<Vec<P2>>)> {
    let mut by: Vec<([u8; 3], Vec<Vec<P2>>)> = Vec::new();
    for (ring, color) in fills(m, a, bands, id) {
        let ring: Vec<P2> = ring.iter().map(|q| P2(q[0], q[1])).collect();
        match by.iter_mut().find(|(c, _)| *c == color) {
            Some((_, rings)) => rings.push(ring),
            None => by.push((color, vec![ring])),
        }
    }
    by
}

/// A band as a legend writes it.
pub fn label(m: &Model, kind: Kind, b: &Band) -> String {
    let n = |v: f64| format!("{}", (v * 10.0).round() / 10.0 + 0.0);
    match kind {
        Kind::Elevation | Kind::Cutfill => format!("{} – {}", m.units.length(b.from), m.units.length(b.to)),
        Kind::Slope => format!("{} – {} %", n(b.from), n(b.to)),
        Kind::Aspect => format!("{} – {}°", n(b.from), n(b.to)),
    }
}

/// The rows of a legend of `view`'s analysis, and each row's colour as `#rrggbb`: none where the view has none.
pub fn legend(m: &Model, view: Guid) -> Option<(Kind, Vec<String>, Vec<String>)> {
    let g = crate::graphics::graphics_of(m, view)?;
    let a = g.surface_analysis.as_ref()?;
    let bands = a.bands(m);
    let rows = bands.iter().map(|b| label(m, a.kind, b)).collect();
    let colors = bands.iter().map(|b| format!("#{:02x}{:02x}{:02x}", b.color[0], b.color[1], b.color[2])).collect();
    Some((a.kind, rows, colors))
}

/// The colour a legend's row holds as `#rrggbb`.
pub fn parsed(color: &str) -> Option<[u8; 3]> {
    let hex = color.strip_prefix('#').filter(|h| h.len() == 6 && h.is_ascii())?;
    let at = |i: usize| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok();
    Some([at(0)?, at(2)?, at(4)?])
}

/// What a view's analysis is, as the `graphics` command tells it: its kind, its own bands, the bands in force and what it
/// colours.
pub fn told(m: &Model, a: &SurfaceAnalysis) -> Value {
    let ids: Vec<Id> = a.ids.iter().filter_map(|g| m.elements.id(*g)).collect();
    json!({"kind": a.kind, "bands": a.bands, "shown": a.bands(m), "ids": ids})
}
