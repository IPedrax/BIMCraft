//! A side of an upright curved wall rolled out flat ([`Round`]), so a pattern is laid on it as on a straight wall's and bent back round
//! it: courses level with the walls beside it, joints as far apart round the wall as along a straight one, closing up as it turns away
//! from whoever looks. The one place that says where the pattern on such a side starts, for whatever draws it or lays it.

use std::f64::consts::{PI, TAU};

use super::side::{Shown, Side};
use crate::drawing_plane::DrawingPlane;
use crate::geom::P2;
use crate::model::{Model, Wall};
use crate::walls;

/// How many places along a side are tried for the one that faces a view the squarest.
const TRIED: usize = 64;

/// A side of an upright curved wall: points of it across, round it from where the wall starts, to the right of whoever looks at it;
/// and up from the wall's base.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Round {
    centre: P2,
    /// The side's own: its pattern counts its units on it, so the inside of a wall has fewer than its outside.
    radius: f64,
    /// The angle the wall starts at, and the one halfway along it, half a turn either way of which all of it lies.
    from: f64,
    mid: f64,
    /// Half of how far round it goes.
    half: f64,
    /// Whether the side faces out from the centre, 1, or in to it, -1; so also which way round across goes.
    out: f64,
    base: f64,
}

impl Round {
    /// Of `side` of wall `w`: none of one that is straight, or leans.
    pub fn of(m: &Model, w: &Wall, side: Side) -> Option<Round> {
        if w.arc == 0.0 || w.slant != 0.0 {
            return None;
        }
        let (centre, r, from, sweep) = walls::Axis::of(w).arc()?;
        let (exterior, interior) = walls::faces(m, w);
        // The exterior is to its left, which is in toward the centre of one that turns left.
        let radius = r - sweep.signum() * if side == Side::Exterior { exterior } else { interior };
        let round = Round {
            centre,
            radius,
            from,
            mid: from + sweep / 2.0,
            half: sweep.abs() / 2.0,
            out: sweep.signum() * side.way(),
            base: m.own_base(w),
        };
        let ok = [radius, from, sweep, round.base].iter().all(|v| v.is_finite()) && centre.is_finite() && radius > 1.0;
        ok.then_some(round)
    }

    pub fn radius(&self) -> f64 {
        self.radius
    }

    /// Point `p` of the building rolled out.
    pub fn flat(&self, p: [f64; 3]) -> P2 {
        let q = P2(p[0], p[1]) - self.centre;
        let angle = self.mid + (q.1.atan2(q.0) - self.mid + PI).rem_euclid(TAU) - PI;
        P2(self.out * (angle - self.from) * self.radius, p[2] - self.base)
    }

    /// The way out from the centre `across` on it.
    fn ray(&self, across: f64) -> P2 {
        let (sin, cos) = (self.from + self.out * across / self.radius).sin_cos();
        P2(cos, sin)
    }

    /// Where a point of it rolled out is in the building.
    pub fn at(&self, q: P2) -> [f64; 3] {
        let p = self.centre + self.ray(q.0) * self.radius;
        [p.0, p.1, q.1 + self.base]
    }

    /// How square it is `across` on it to whoever looks from `back`: the cosine of the angle between, below zero facing away.
    pub fn square(&self, across: f64, back: P2) -> f64 {
        self.out * self.ray(across).dot(back)
    }

    /// How far across it is what `view` shows of it at `x` along the view's line: none past its ends, or where it faces away.
    pub fn across(&self, view: DrawingPlane, x: f64) -> Option<f64> {
        let right = P2(view.right[0], view.right[1]);
        let u = (x - view.project([self.centre.0, self.centre.1, 0.0]).0) / self.radius;
        if !u.is_finite() || u.abs() > 1.0 {
            return None;
        }
        // Of the two places there, the one whose face is toward whoever looks: away from them is to the left of the view's right.
        let ray = right * u + right.perp() * (-self.out * (1.0 - u * u).sqrt());
        let turn = (ray.1.atan2(ray.0) - self.mid + PI).rem_euclid(TAU) - PI;
        (turn.abs() <= self.half + 1e-6).then_some(self.out * (self.mid + turn - self.from) * self.radius)
    }

    /// The place across it that faces `view` the squarest, and how square; of two alike, the nearer the middle of the wall.
    pub fn squarest(&self, view: DrawingPlane) -> (f64, f64) {
        let back = P2(view.right[0], view.right[1]).perp() * -1.0;
        let length = self.out * 2.0 * (self.mid - self.from) * self.radius;
        // From the middle out, so the first of those alike is the nearest it.
        let places = (0..=TRIED).map(|k| {
            let off = k.div_ceil(2) as f64 / TRIED as f64;
            length * if k % 2 == 0 { 0.5 + off } else { 0.5 - off }
        });
        places.fold((length / 2.0, f64::NEG_INFINITY), |best, across| {
            let square = self.square(across, back);
            if square > best.1 + 1e-9 { (across, square) } else { best }
        })
    }

    /// How far off whoever looks at `view` the place `across` on it is, from anywhere.
    pub fn away(&self, view: DrawingPlane, across: f64) -> f64 {
        let p = self.at(P2(across, 0.0));
        P2(p[0], p[1]).dot(P2(view.right[0], view.right[1]).perp())
    }

    /// What `view` shows of it about `across`, as of the flat that touches it there: lines on it there run as they do on that.
    pub(super) fn shown(&self, view: DrawingPlane, across: f64) -> Option<Shown> {
        let to_right = self.ray(across).perp() * self.out;
        let there = Shown::on(view, self.at(P2(across, 0.0)), [to_right.0, to_right.1, 0.0], [0.0, 0.0, 1.0])?;
        Some(there.counted_from(across))
    }

    /// The line `a` to `b` of it rolled out, as chords no more than `step` radians long. A level one is left whole, as every view along
    /// the ground shows it straight; any other is left out where it is less than `least` square to `back`, as such lines run together.
    pub fn chords(&self, [a, b]: [P2; 2], step: f64, least: f64, back: P2) -> Vec<[P2; 2]> {
        if (a.1 - b.1).abs() <= 1e-6 * (1.0 + (b.0 - a.0).abs()) {
            return vec![[a, b]];
        }
        let n = ((b.0 - a.0).abs() / (self.radius * step)).ceil().clamp(1.0, 2000.0) as usize;
        let at = |k: usize| if k == n { b } else { a + (b - a) * (k as f64 / n as f64) };
        (0..n).map(|k| [at(k), at(k + 1)]).filter(|[p, q]| self.square((p.0 + q.0) / 2.0, back) >= least).collect()
    }
}
