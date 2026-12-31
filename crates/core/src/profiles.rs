//! Steel sections: the shape a column's or a beam's type may have besides a plain rectangle or circle. The standard ones, by
//! name, are the library's ([`crate::steel_library`]).
//!
//! A type keeps its `width` (across: an I's flange, a channel's flange, a T's flange, an angle's horizontal leg) and `depth`
//! (an I's, a channel's or a T's height, an angle's vertical leg); a [`Profile`] adds the shape and its plate thicknesses. Its
//! coordinates are those of IFC's parameterized profiles: x across the width, y along the depth, the origin in the middle of
//! the box round it; one `turned` is turned half round in that plane, as IFC turns a profile by its own axes (a T's flange
//! below: an inverted T, a foundation beam's). The outline (a plan's cut of a column) rounds its root fillets; the pieces (what the 3D view and sections build) are
//! rectangles and convex polygons whose union is the section, so a section's cut of a beam is exact.

use serde::{Deserialize, Serialize};

use crate::geom::P2;

/// Segments a root fillet's quarter circle is drawn with.
const ARC: usize = 4;

/// Sides a circular hollow section's rings are drawn with.
pub const SIDES: usize = 24;

/// Steel's density, kg/m³, which a section's weight per metre is worked out with.
pub const STEEL_DENSITY: f64 = 7850.0;

/// The shape of a steel section.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shape {
    /// An I or H: two flanges and a web between their middles (IPE, HE).
    I,
    /// A channel: two flanges and a web along one side (UPE; parallel flanges).
    U,
    /// An angle: two legs at a corner.
    L,
    /// A T: a flange on top and a web down from its middle (turned, an inverted T).
    T,
    /// A rectangular (or square) hollow section, a tube.
    Rhs,
    /// A circular hollow section, a pipe.
    Chs,
    /// A curb's: a rectangle whose top corner on the paving's side (the left of the way it runs) is cut off straight,
    /// `web` across and `flange` down.
    Splayed,
    /// A curb's, half battered: as a splayed one, its cut steep, a little across (`web`) over much of its face (`flange`).
    Battered,
    /// A curb's: a rectangle whose top corner on the paving's side is rounded by `radius`.
    Bullnose,
}

impl Shape {
    /// The shape a word names: I (or H), U (or C, channel), L (angle), T (tee), RHS (SHS, tube) or CHS (pipe), in any case.
    pub fn parse(s: &str) -> Option<Shape> {
        match s.trim().to_lowercase().as_str() {
            "i" | "h" => Some(Shape::I),
            "u" | "c" | "channel" => Some(Shape::U),
            "l" | "angle" => Some(Shape::L),
            "t" | "tee" => Some(Shape::T),
            "rhs" | "shs" | "tube" => Some(Shape::Rhs),
            "chs" | "pipe" => Some(Shape::Chs),
            "splayed" => Some(Shape::Splayed),
            "battered" | "half_battered" | "half battered" => Some(Shape::Battered),
            "bullnose" => Some(Shape::Bullnose),
            _ => None,
        }
    }

    /// Its name, as a file and a schedule write it.
    pub fn word(self) -> &'static str {
        match self {
            Shape::I => "I",
            Shape::U => "U",
            Shape::L => "L",
            Shape::T => "T",
            Shape::Rhs => "RHS",
            Shape::Chs => "CHS",
            Shape::Splayed => "Splayed",
            Shape::Battered => "Half Battered",
            Shape::Bullnose => "Bullnose",
        }
    }

    /// Whether it is a curb's section, not a steel one.
    pub fn curb(self) -> bool {
        matches!(self, Shape::Splayed | Shape::Battered | Shape::Bullnose)
    }
}

fn is_zero(x: &f64) -> bool {
    *x == 0.0
}

/// A type's section, besides its width and depth: its shape, the name it has in a catalogue (`IPE 300`), and its plates: an
/// I's, a channel's or a T's `web` and `flange` thickness, an angle's or a hollow section's wall `thickness`, and the `radius`
/// of the fillets where an I's, a channel's, a T's or an angle's plates meet (a rectangular tube's outer corners'); `turned`, turned half round in its plane.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub shape: Shape,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub web: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub flange: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub thickness: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub radius: f64,
    /// How much an I's or a channel's flanges taper, a rise over a run (0.14, IPN's 14 %): 0, their faces are parallel. The
    /// `flange` thickness is then that a quarter of an I's width from its edge, half a channel's.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub slope: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub turned: bool,
}

/// A piece of a section: a rectangle from its lower left corner to its upper right, or a convex polygon, counter-clockwise.
#[derive(Clone, Debug, PartialEq)]
pub enum Piece {
    Rect(P2, P2),
    Convex(Vec<P2>),
}

impl Piece {
    /// Its outline, counter-clockwise.
    pub fn ring(&self) -> Vec<P2> {
        match self {
            Piece::Rect(lo, hi) => vec![*lo, P2(hi.0, lo.1), *hi, P2(lo.0, hi.1)],
            Piece::Convex(pts) => pts.clone(),
        }
    }
}

/// A corner of an outline, and the radius it is rounded inside with (0: sharp).
type Corner = (P2, f64);

/// The quarter circle that rounds corner `i` of `corners` (none for a sharp one): from where it leaves the edge before the
/// corner to where it meets the one after.
fn fillet(corners: &[Corner], i: usize) -> Option<(P2, Vec<P2>)> {
    let n = corners.len();
    let (v, r) = *corners.get(i)?;
    if r <= 0.0 || n < 3 {
        return None;
    }
    let (prev, next) = (corners.get((i + n - 1) % n)?.0, corners.get((i + 1) % n)?.0);
    let (e1, e2) = ((prev - v).unit(), (next - v).unit());
    // Square, a circle's centre is a radius along both edges; else (a tapered flange's root) on the line halfway between them.
    let (o, reach) = match e1.dot(e2) {
        c if c.abs() < 1e-12 => (v + (e1 + e2) * r, r),
        c => {
            let half = c.clamp(-1.0, 1.0).acos() / 2.0;
            (v + (e1 + e2).unit() * (r / half.sin()), r / half.tan())
        }
    };
    let (t1, t2) = (v + e1 * reach, v + e2 * reach);
    let a1 = (t1.1 - o.1).atan2(t1.0 - o.0);
    let a2 = (t2.1 - o.1).atan2(t2.0 - o.0);
    let mut da = a2 - a1;
    while da > std::f64::consts::PI {
        da -= std::f64::consts::TAU;
    }
    while da < -std::f64::consts::PI {
        da += std::f64::consts::TAU;
    }
    let arc = (0..=ARC)
        .map(|k| {
            let a = a1 + da * k as f64 / ARC as f64;
            o + P2(a.cos(), a.sin()) * r
        })
        .collect();
    Some((v, arc))
}

/// The outline through `corners`, each rounded by its radius.
fn rounded(corners: &[Corner]) -> Vec<P2> {
    (0..corners.len())
        .flat_map(|i| match fillet(corners, i) {
            Some((_, arc)) => arc,
            None => corners.get(i).map(|c| c.0).into_iter().collect(),
        })
        .collect()
}

/// The fillets of `corners` as pieces: each the triangles from its corner to its arc.
fn fans(corners: &[Corner]) -> Vec<Piece> {
    (0..corners.len())
        .filter_map(|i| fillet(corners, i))
        .flat_map(|(v, arc)| arc.windows(2).filter_map(|w| Some(Piece::Convex(vec![v, *w.first()?, *w.get(1)?]))).collect::<Vec<_>>())
        .collect()
}

/// A circle's points, counter-clockwise from half a side past east: no corner on its axes, so a section through its middle
/// crosses its sides, not its corners.
fn circle(r: f64) -> Vec<P2> {
    (0..SIDES)
        .map(|k| {
            let a = std::f64::consts::TAU * (k as f64 + 0.5) / SIDES as f64;
            P2(a.cos(), a.sin()) * r
        })
        .collect()
}

/// Compact, allocation-free shape identity used by derived geometry caches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct GeometryKey {
    shape: Shape,
    plates: [u64; 5],
    turned: bool,
}

impl GeometryKey {
    pub(crate) fn profile(self) -> Profile {
        let [web, flange, thickness, radius, slope] = self.plates.map(f64::from_bits);
        Profile { shape: self.shape, name: String::new(), web, flange, thickness, radius, slope, turned: self.turned }
    }
}

impl Profile {
    pub(crate) fn geometry_key(&self) -> GeometryKey {
        GeometryKey {
            shape: self.shape,
            plates: [self.web, self.flange, self.thickness, self.radius, self.slope].map(f64::to_bits),
            turned: self.turned,
        }
    }

    /// How thick a tapered flange is at its edge and at the web's face; the same where it doesn't taper.
    pub(crate) fn taper(&self, width: f64) -> (f64, f64) {
        let (at, face) = match self.shape {
            Shape::I => (width / 4.0, width / 2.0 - self.web / 2.0),
            _ => (width / 2.0, width - self.web),
        };
        (self.flange - self.slope * at, self.flange + self.slope * (face - at))
    }

    /// Whether its flanges taper.
    fn tapered(&self) -> bool {
        self.slope > 0.0 && matches!(self.shape, Shape::I | Shape::U)
    }

    /// Lateral perimeter, mm, including the inner surface of hollow sections.
    pub fn perimeter(&self, width: f64, depth: f64) -> f64 {
        let r = self.radius;
        let rounded_corner = (2.0 - std::f64::consts::FRAC_PI_2) * r;
        if self.tapered() {
            return self.rings(width, depth).iter().flat_map(|ring| crate::geom::ring_edges(ring)).map(|(a, b)| a.dist(b)).sum();
        }
        match self.shape {
            Shape::I => 4.0 * width + 2.0 * depth - 2.0 * self.web - 4.0 * rounded_corner,
            Shape::U => 4.0 * width + 2.0 * depth - 2.0 * self.web - 2.0 * rounded_corner,
            Shape::L => 2.0 * (width + depth) - rounded_corner,
            Shape::T => 2.0 * (width + depth) - 2.0 * rounded_corner,
            Shape::Rhs => {
                4.0 * (width + depth - 2.0 * self.thickness)
                    - 4.0 * (rounded_corner + (2.0 - std::f64::consts::FRAC_PI_2) * (r - self.thickness).max(0.0))
            }
            Shape::Chs => std::f64::consts::PI * (2.0 * width - 2.0 * self.thickness),
            Shape::Splayed | Shape::Battered | Shape::Bullnose => {
                self.rings(width, depth).iter().flat_map(|ring| crate::geom::ring_edges(ring)).map(|(a, b)| a.dist(b)).sum()
            }
        }
    }

    /// The corners of its outline, counter-clockwise, with the radius each is rounded by; none for a hollow section.
    fn corners(&self, width: f64, depth: f64) -> Vec<Corner> {
        let (hw, hd, r) = (width / 2.0, depth / 2.0, self.radius);
        let p = |x: f64, y: f64, r: f64| (P2(x, y), r);
        match self.shape {
            Shape::I => {
                let (t, (e, f)) = (self.web / 2.0, self.taper(width));
                vec![
                    p(-hw, -hd, 0.0),
                    p(hw, -hd, 0.0),
                    p(hw, -hd + e, 0.0),
                    p(t, -hd + f, r),
                    p(t, hd - f, r),
                    p(hw, hd - e, 0.0),
                    p(hw, hd, 0.0),
                    p(-hw, hd, 0.0),
                    p(-hw, hd - e, 0.0),
                    p(-t, hd - f, r),
                    p(-t, -hd + f, r),
                    p(-hw, -hd + e, 0.0),
                ]
            }
            // The web along the west side, the flanges reaching east from it.
            Shape::U => {
                let (w, (e, f)) = (self.web, self.taper(width));
                vec![
                    p(-hw, -hd, 0.0),
                    p(hw, -hd, 0.0),
                    p(hw, -hd + e, 0.0),
                    p(-hw + w, -hd + f, r),
                    p(-hw + w, hd - f, r),
                    p(hw, hd - e, 0.0),
                    p(hw, hd, 0.0),
                    p(-hw, hd, 0.0),
                ]
            }
            // One leg up the west side, the other along the bottom.
            Shape::L => {
                let t = self.thickness;
                vec![p(-hw, -hd, 0.0), p(hw, -hd, 0.0), p(hw, -hd + t, 0.0), p(-hw + t, -hd + t, r), p(-hw + t, hd, 0.0), p(-hw, hd, 0.0)]
            }
            // The flange along the top, the web down from its middle.
            Shape::T => {
                let (t, f) = (self.web / 2.0, self.flange);
                vec![
                    p(-t, -hd, 0.0),
                    p(t, -hd, 0.0),
                    p(t, hd - f, r),
                    p(hw, hd - f, 0.0),
                    p(hw, hd, 0.0),
                    p(-hw, hd, 0.0),
                    p(-hw, hd - f, 0.0),
                    p(-t, hd - f, r),
                ]
            }
            Shape::Rhs | Shape::Chs => Vec::new(),
            // The paving is to the left of the way a curb runs, +x here: the corner cut off or rounded is the top one there.
            Shape::Splayed | Shape::Battered => {
                vec![p(-hw, -hd, 0.0), p(hw, -hd, 0.0), p(hw, hd - self.flange, 0.0), p(hw - self.web, hd, 0.0), p(-hw, hd, 0.0)]
            }
            Shape::Bullnose => vec![p(-hw, -hd, 0.0), p(hw, -hd, 0.0), p(hw, hd, r), p(-hw, hd, 0.0)],
        }
    }

    /// Its outline: the outer ring, counter-clockwise, and a hollow section's inner one, clockwise.
    pub fn rings(&self, width: f64, depth: f64) -> Vec<Vec<P2>> {
        let (hw, hd, t) = (width / 2.0, depth / 2.0, self.thickness);
        let rect = |x: f64, y: f64| vec![P2(-x, -y), P2(x, -y), P2(x, y), P2(-x, y)];
        let rings = match self.shape {
            Shape::Rhs => {
                let round = |x: f64, y: f64, r: f64| {
                    if r > 0.0 { rounded(&rect(x, y).into_iter().map(|q| (q, r)).collect::<Vec<_>>()) } else { rect(x, y) }
                };
                let mut inner = round(hw - t, hd - t, self.radius - t);
                inner.reverse();
                vec![round(hw, hd, self.radius), inner]
            }
            Shape::Chs => {
                let mut inner = circle(hw - t);
                inner.reverse();
                vec![circle(hw), inner]
            }
            _ => vec![rounded(&self.corners(width, depth))],
        };
        rings.into_iter().map(|r| r.into_iter().map(|q| self.turn(q)).collect()).collect()
    }

    /// Point `q` of the section as it stands: turned half round about its middle when it is `turned`.
    fn turn(&self, q: P2) -> P2 {
        if self.turned { P2(-q.0, -q.1) } else { q }
    }

    /// Whether it has a hole: a tube or a pipe.
    pub fn hollow(&self) -> bool {
        matches!(self.shape, Shape::Rhs | Shape::Chs)
    }

    /// Rectangles and convex polygons whose union is the section.
    pub fn pieces(&self, width: f64, depth: f64) -> Vec<Piece> {
        let (hw, hd) = (width / 2.0, depth / 2.0);
        let rect = |x0: f64, y0: f64, x1: f64, y1: f64| Piece::Rect(P2(x0, y0), P2(x1, y1));
        let mut out = match self.shape {
            // Each flange is one convex piece, thicker toward the web, which stands between them.
            Shape::I | Shape::U if self.tapered() => {
                let (e, f) = self.taper(width);
                let (w0, w1) = if self.shape == Shape::I { (-self.web / 2.0, self.web / 2.0) } else { (-hw, -hw + self.web) };
                let mut under = vec![P2(-hw, -hd), P2(hw, -hd), P2(hw, -hd + e), P2(w1, -hd + f)];
                if self.shape == Shape::I {
                    under.extend([P2(w0, -hd + f), P2(-hw, -hd + e)]);
                } else {
                    under.push(P2(-hw, -hd + f));
                }
                let over = under.iter().rev().map(|q| P2(q.0, -q.1)).collect();
                vec![Piece::Convex(under), rect(w0, -hd + f, w1, hd - f), Piece::Convex(over)]
            }
            Shape::I => {
                let (t, f) = (self.web / 2.0, self.flange);
                vec![rect(-hw, -hd, hw, -hd + f), rect(-t, -hd + f, t, hd - f), rect(-hw, hd - f, hw, hd)]
            }
            Shape::U => {
                let (w, f) = (self.web, self.flange);
                vec![rect(-hw, -hd, hw, -hd + f), rect(-hw, -hd + f, -hw + w, hd - f), rect(-hw, hd - f, hw, hd)]
            }
            Shape::L => {
                let t = self.thickness;
                vec![rect(-hw, -hd, -hw + t, hd), rect(-hw + t, -hd, hw, -hd + t)]
            }
            Shape::T => {
                let (t, f) = (self.web / 2.0, self.flange);
                vec![rect(-hw, hd - f, hw, hd), rect(-t, -hd, t, hd - f)]
            }
            // Rounded, its four walls between its corners, and each corner's piece of a ring.
            Shape::Rhs if self.radius > 0.0 => {
                let (t, r) = (self.thickness, self.radius);
                let k = r.max(t);
                let mut out = vec![
                    rect(-hw + k, -hd, hw - k, -hd + t),
                    rect(-hw + k, hd - t, hw - k, hd),
                    rect(-hw, -hd + k, -hw + t, hd - k),
                    rect(hw - t, -hd + k, hw, hd - k),
                ];
                for (n, (x, y)) in [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)].into_iter().enumerate() {
                    let o = P2(x * (hw - r), y * (hd - r));
                    let at = |i: usize, r: f64| {
                        let a = (n as f64 + i as f64 / ARC as f64) * std::f64::consts::FRAC_PI_2;
                        o + P2(a.cos(), a.sin()) * r
                    };
                    if r > t {
                        out.extend((0..ARC).map(|i| Piece::Convex(vec![at(i, r - t), at(i, r), at(i + 1, r), at(i + 1, r - t)])));
                    } else {
                        // Its inner corner is square: the wall's own square, its outer corner rounded.
                        let inner = P2(x * (hw - t), y * (hd - t));
                        let (first, last) = if x * y > 0.0 {
                            (P2(x * hw, inner.1), P2(inner.0, y * hd))
                        } else {
                            (P2(inner.0, y * hd), P2(x * hw, inner.1))
                        };
                        let mut ring = vec![inner, first];
                        ring.extend((0..=ARC).map(|i| at(i, r)));
                        ring.push(last);
                        ring.dedup_by(|a, b| a.dist(*b) < 1e-9);
                        out.push(Piece::Convex(ring));
                    }
                }
                return out;
            }
            Shape::Rhs => {
                let t = self.thickness;
                vec![
                    rect(-hw, -hd, hw, -hd + t),
                    rect(-hw, hd - t, hw, hd),
                    rect(-hw, -hd + t, -hw + t, hd - t),
                    rect(hw - t, -hd + t, hw, hd - t),
                ]
            }
            Shape::Chs => {
                let (outer, inner) = (circle(hw), circle(hw - self.thickness));
                (0..SIDES)
                    .filter_map(|k| {
                        let j = (k + 1) % SIDES;
                        Some(Piece::Convex(vec![*inner.get(k)?, *outer.get(k)?, *outer.get(j)?, *inner.get(j)?]))
                    })
                    .collect()
            }
            // A curb's section is one convex piece: its outline.
            Shape::Splayed | Shape::Battered | Shape::Bullnose => vec![Piece::Convex(rounded(&self.corners(width, depth)))],
        };
        out.extend(fans(&self.corners(width, depth)));
        if !self.turned {
            return out;
        }
        out.into_iter()
            .map(|piece| match piece {
                // Turned half round, a rectangle's lower left corner is its upper right one, turned.
                Piece::Rect(lo, hi) => Piece::Rect(self.turn(hi), self.turn(lo)),
                Piece::Convex(pts) => Piece::Convex(pts.into_iter().map(|q| self.turn(q)).collect()),
            })
            .collect()
    }

    /// Its cross-section's area, mm², with its fillets.
    pub fn area(&self, width: f64, depth: f64) -> f64 {
        let (b, h, r) = (width, depth, self.radius);
        let fillet = (1.0 - std::f64::consts::FRAC_PI_4) * r * r;
        if self.tapered() {
            let (e, f) = self.taper(width);
            let (sides, reach) = if self.shape == Shape::I { (4.0, (b - self.web) / 2.0) } else { (2.0, b - self.web) };
            // The fillet of a corner a little under or over square.
            let half = (std::f64::consts::FRAC_PI_2 + self.slope.atan()) / 2.0;
            let fillet = r * r * (1.0 / half.tan() - (std::f64::consts::FRAC_PI_2 - half));
            return h * self.web + sides * ((e + f) / 2.0 * reach + fillet);
        }
        match self.shape {
            Shape::I => 2.0 * b * self.flange + (h - 2.0 * self.flange) * self.web + 4.0 * fillet,
            Shape::U => 2.0 * b * self.flange + (h - 2.0 * self.flange) * self.web + 2.0 * fillet,
            Shape::L => self.thickness * (b + h - self.thickness) + fillet,
            Shape::T => b * self.flange + (h - self.flange) * self.web + 2.0 * fillet,
            Shape::Rhs => {
                let within = (1.0 - std::f64::consts::FRAC_PI_4) * (r - self.thickness).max(0.0).powi(2);
                b * h - (b - 2.0 * self.thickness) * (h - 2.0 * self.thickness) - 4.0 * (fillet - within)
            }
            Shape::Chs => std::f64::consts::FRAC_PI_4 * (b * b - (b - 2.0 * self.thickness).powi(2)),
            Shape::Splayed | Shape::Battered => b * h - self.web * self.flange / 2.0,
            Shape::Bullnose => b * h - fillet,
        }
    }

    /// Why it isn't a section `width` by `depth` (and `round` or not) can be, if it isn't: its plates must fit.
    pub fn check(&self, who: &str, width: f64, depth: f64, round: bool) -> Result<(), String> {
        for (what, x) in
            [("web", self.web), ("flange", self.flange), ("thickness", self.thickness), ("radius", self.radius), ("slope", self.slope)]
        {
            if !x.is_finite() || x < 0.0 {
                return Err(format!("{who}: its profile's {what} must be a length of 0 or more, got {x}"));
            }
        }
        if self.name.chars().count() > crate::model::MAX_TEXT {
            return Err(format!("{who}: its profile's name is longer than {} characters", crate::model::MAX_TEXT));
        }
        if self.slope > 0.0 && !matches!(self.shape, Shape::I | Shape::U) {
            return Err(format!("{who}: only an I's and a channel's flanges taper, not a {} section's", self.shape.word()));
        }
        let need = |what: &str, x: f64| -> Result<(), String> {
            if x > 0.0 { Ok(()) } else { Err(format!("{who}: a {} section needs its `{what}`", self.shape.word())) }
        };
        let fits = |ok: bool, why: String| if ok { Ok(()) } else { Err(format!("{who}: {why}")) };
        let (r, small) = (self.radius, width.min(depth));
        if (self.shape == Shape::Chs) != round {
            return Err(format!("{who}: a circular hollow section is round, and only it: give it `width` (its diameter), not `round`"));
        }
        match self.shape {
            Shape::I | Shape::U => {
                need("web", self.web)?;
                need("flange", self.flange)?;
                let sides = if self.shape == Shape::I { self.web + 2.0 * r } else { self.web + r };
                fits(sides < width, format!("its web ({} mm) and fillets don't fit in its width ({width} mm)", self.web))?;
                let (edge, root) = self.taper(width);
                fits(edge > 0.0, format!("its flanges taper to nothing before their edges (`slope` {})", self.slope))?;
                fits(
                    2.0 * (root.max(self.flange) + r) < depth,
                    format!("its flanges ({} mm each) and fillets don't fit in its depth ({depth} mm)", self.flange),
                )
            }
            Shape::L => {
                need("thickness", self.thickness)?;
                fits(self.thickness + r < small, format!("its legs ({} mm thick) and fillet don't fit in it", self.thickness))
            }
            Shape::T => {
                need("web", self.web)?;
                need("flange", self.flange)?;
                fits(self.web + 2.0 * r < width, format!("its web ({} mm) and fillets don't fit in its width ({width} mm)", self.web))?;
                fits(self.flange + r < depth, format!("its flange ({} mm) and fillets don't fit in its depth ({depth} mm)", self.flange))
            }
            Shape::Rhs | Shape::Chs => {
                need("thickness", self.thickness)?;
                fits(2.0 * self.thickness < small, format!("its walls ({} mm thick) leave no hole", self.thickness))?;
                fits(2.0 * r < small, format!("its rounded corners ({r} mm) don't fit in it"))
            }
            Shape::Splayed | Shape::Battered => {
                need("web", self.web)?;
                need("flange", self.flange)?;
                fits(self.web < width, format!("its cut ({} mm across) doesn't fit in its width ({width} mm)", self.web))?;
                fits(self.flange < depth, format!("its cut ({} mm down) doesn't fit in its depth ({depth} mm)", self.flange))
            }
            Shape::Bullnose => {
                need("radius", r)?;
                fits(r <= small, format!("its rounded corner ({r} mm) doesn't fit in it"))
            }
        }
    }
}

/// A section of the library of standard ones ([`crate::steel_library`]) by its name, in any case and spacing (`IPE 300`,
/// `ipe300`, `HEA 200`, `HE 200 A`): its width, its depth and its profile, named as the catalogue names it.
pub fn catalogue(name: &str) -> Option<(f64, f64, Profile)> {
    crate::steel_library::find(name).map(|z| (z.width, z.depth, z.profile.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area_of(rings: &[Vec<P2>]) -> f64 {
        rings.iter().map(|r| crate::geom::area(r)).sum()
    }

    #[test]
    fn the_catalogue_reads_its_names_in_any_spelling_and_has_the_standards_weights() {
        for name in ["IPE 300", "ipe300", " IPE  300 "] {
            let (b, h, p) = catalogue(name).unwrap();
            assert_eq!((b, h, p.web, p.flange, p.radius, p.name.as_str()), (150.0, 300.0, 7.1, 10.7, 15.0, "IPE 300"));
        }
        assert_eq!(catalogue("HE 300 A"), catalogue("HEA 300"));
        assert!(catalogue("IPE 301").is_none() && catalogue("XYZ 300").is_none() && catalogue("").is_none());
        // The tables' masses per metre: IPE 300 42.2 kg/m, HEA 300 88.3, HEB 300 117, IPE 600 122.
        for (name, kg) in [("IPE 300", 42.2), ("HEA 300", 88.3), ("HEB 300", 117.0), ("IPE 600", 122.0), ("HEB 100", 20.4)] {
            let (b, h, p) = catalogue(name).unwrap();
            let per_metre = p.area(b, h) * 1e-6 * STEEL_DENSITY;
            assert!((per_metre - kg).abs() / kg < 0.01, "{name}: {per_metre} kg/m, not {kg}");
        }
    }

    #[test]
    fn every_shapes_outline_and_pieces_cover_its_area() {
        let shapes = [
            (
                Profile {
                    shape: Shape::I,
                    name: String::new(),
                    web: 7.1,
                    flange: 10.7,
                    thickness: 0.0,
                    radius: 15.0,
                    slope: 0.0,
                    turned: false,
                },
                150.0,
                300.0,
            ),
            (
                Profile {
                    shape: Shape::U,
                    name: String::new(),
                    web: 7.0,
                    flange: 11.0,
                    thickness: 0.0,
                    radius: 13.0,
                    slope: 0.0,
                    turned: false,
                },
                90.0,
                200.0,
            ),
            (
                Profile {
                    shape: Shape::L,
                    name: String::new(),
                    web: 0.0,
                    flange: 0.0,
                    thickness: 10.0,
                    radius: 12.0,
                    slope: 0.0,
                    turned: false,
                },
                100.0,
                150.0,
            ),
            (
                Profile {
                    shape: Shape::Rhs,
                    name: String::new(),
                    web: 0.0,
                    flange: 0.0,
                    thickness: 8.0,
                    radius: 0.0,
                    slope: 0.0,
                    turned: false,
                },
                200.0,
                100.0,
            ),
            (
                Profile {
                    shape: Shape::Rhs,
                    name: String::new(),
                    web: 0.0,
                    flange: 0.0,
                    thickness: 8.0,
                    radius: 16.0,
                    slope: 0.0,
                    turned: false,
                },
                200.0,
                100.0,
            ),
            (
                Profile {
                    shape: Shape::Rhs,
                    name: String::new(),
                    web: 0.0,
                    flange: 0.0,
                    thickness: 8.0,
                    radius: 5.0,
                    slope: 0.0,
                    turned: false,
                },
                200.0,
                100.0,
            ),
            // IPN 300 and UPN 200: their flanges taper.
            (
                Profile {
                    shape: Shape::I,
                    name: String::new(),
                    web: 10.8,
                    flange: 16.2,
                    thickness: 0.0,
                    radius: 10.8,
                    slope: 0.14,
                    turned: false,
                },
                125.0,
                300.0,
            ),
            (
                Profile {
                    shape: Shape::U,
                    name: String::new(),
                    web: 8.5,
                    flange: 11.5,
                    thickness: 0.0,
                    radius: 11.5,
                    slope: 0.08,
                    turned: true,
                },
                75.0,
                200.0,
            ),
            (
                Profile {
                    shape: Shape::Chs,
                    name: String::new(),
                    web: 0.0,
                    flange: 0.0,
                    thickness: 6.0,
                    radius: 0.0,
                    slope: 0.0,
                    turned: false,
                },
                168.3,
                168.3,
            ),
            (
                Profile {
                    shape: Shape::T,
                    name: String::new(),
                    web: 400.0,
                    flange: 500.0,
                    thickness: 0.0,
                    radius: 50.0,
                    slope: 0.0,
                    turned: false,
                },
                1500.0,
                1000.0,
            ),
            (
                Profile {
                    shape: Shape::T,
                    name: String::new(),
                    web: 400.0,
                    flange: 500.0,
                    thickness: 0.0,
                    radius: 50.0,
                    slope: 0.0,
                    turned: true,
                },
                1500.0,
                1000.0,
            ),
        ];
        for (p, w, d) in shapes {
            let exact = p.area(w, d);
            let outline = area_of(&p.rings(w, d));
            let pieces: f64 = p.pieces(w, d).iter().map(|q| crate::geom::area(&q.ring())).sum();
            // Polygons a little inside the arcs: within two percent of the area.
            assert!((outline - exact).abs() / exact < 0.02, "{:?}: outline {outline} of {exact}", p.shape);
            assert!((pieces - outline).abs() / exact < 1e-6, "{:?}: pieces {pieces} of {outline}", p.shape);
            assert!(p.pieces(w, d).iter().all(|q| crate::geom::area(&q.ring()) > 0.0), "{:?}: counter-clockwise", p.shape);
            // Within the box round it.
            for q in p.rings(w, d).iter().flatten() {
                assert!(q.0.abs() <= w / 2.0 + 1e-9 && q.1.abs() <= d / 2.0 + 1e-9, "{:?}", p.shape);
            }
            // A T's flange is on top, a turned one's below.
            if p.shape == Shape::T {
                let flange = p.pieces(w, d).into_iter().find(|q| matches!(q, Piece::Rect(lo, hi) if hi.0 - lo.0 == w));
                let Some(Piece::Rect(lo, hi)) = flange else { panic!("no flange") };
                assert_eq!(if p.turned { lo.1 } else { hi.1 }, if p.turned { -d / 2.0 } else { d / 2.0 }, "{lo:?} {hi:?}");
            }
        }
    }

    #[test]
    fn a_profile_whose_plates_dont_fit_is_refused() {
        let i = |web, flange, radius| Profile {
            shape: Shape::I,
            name: String::new(),
            web,
            flange,
            thickness: 0.0,
            radius,
            slope: 0.0,
            turned: false,
        };
        assert!(i(7.0, 10.0, 15.0).check("t", 150.0, 300.0, false).is_ok());
        assert!(i(0.0, 10.0, 0.0).check("t", 150.0, 300.0, false).unwrap_err().contains("web"));
        assert!(i(160.0, 10.0, 0.0).check("t", 150.0, 300.0, false).unwrap_err().contains("width"));
        assert!(i(7.0, 150.0, 0.0).check("t", 150.0, 300.0, false).unwrap_err().contains("depth"));
        assert!(i(7.0, 10.0, f64::NAN).check("t", 150.0, 300.0, false).is_err());
        assert!(i(7.0, 10.0, 0.0).check("t", 150.0, 300.0, true).unwrap_err().contains("round"));
        let chs = Profile {
            shape: Shape::Chs,
            name: String::new(),
            web: 0.0,
            flange: 0.0,
            thickness: 90.0,
            radius: 0.0,
            slope: 0.0,
            turned: false,
        };
        assert!(chs.check("t", 168.3, 168.3, true).unwrap_err().contains("hole"));
    }
}
