//! Plan and section geometry for a profile swept around a circle.

use std::f64::consts::{FRAC_PI_2, TAU};
use std::sync::Arc;

use crate::geom::{self, P2, Region};
use crate::view3d::{self, P3};
use crate::walls;

fn radial_extent(ring: &[P2]) -> (f64, f64) {
    ring.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), q| (lo.min(q.0), hi.max(q.0)))
}

/// A circular sweep between square profile frames, with a short loft at either end where a cut is mitred.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ArcSweep {
    center: P2,
    radius: f64,
    start: f64,
    sweep: f64,
    z: f64,
    regions: Arc<[Region]>,
    ends: [(P2, P2); 2],
    transition: [Option<(P2, P2)>; 2],
}

impl ArcSweep {
    pub(crate) fn new(
        (center, radius, start, sweep): (P2, f64, f64, f64),
        z: f64,
        regions: Arc<[Region]>,
        ends: [(P2, P2); 2],
        transition: [Option<(P2, P2)>; 2],
    ) -> Self {
        Self { center, radius, start, sweep, z, regions, ends, transition }
    }

    fn turn(&self, angle: f64) -> f64 {
        let turn = ((angle - self.start) * self.sweep.signum()).rem_euclid(TAU);
        if turn > TAU - 1e-10 { turn - TAU } else { turn }
    }

    fn angle(&self, p: P2) -> f64 {
        let p = p - self.center;
        p.1.atan2(p.0)
    }

    fn limits(&self) -> [f64; 2] {
        [
            self.transition[0].map_or(0.0, |(p, _)| self.turn(self.angle(p))),
            self.transition[1].map_or(self.sweep.abs(), |(p, _)| self.turn(self.angle(p))),
        ]
    }

    fn radial(&self, turn: f64) -> P2 {
        let (sin, cos) = (self.start + turn * self.sweep.signum()).sin_cos();
        P2(cos, sin)
    }

    fn radius_at(&self, x: f64) -> f64 {
        self.radius + x * self.sweep.signum()
    }

    /// Axis-aligned extrema between mesh stations, to keep section plane rejection conservative.
    pub(crate) fn corners(&self, out: &mut Vec<P3>) {
        let [first, last] = self.limits();
        for i in 0..4 {
            let turn = self.turn(f64::from(i) * FRAC_PI_2);
            if turn >= first && turn <= last {
                let radial = self.radial(turn);
                out.extend(self.regions.iter().flat_map(|r| &r.outer).map(|q| {
                    let p = self.center + radial * self.radius_at(q.0);
                    [p.0, p.1, self.z + q.1]
                }));
            }
        }
    }

    /// The cut at height `z`, or the whole profile projected down. Chord error is evaluated at the drawing's scale.
    pub(crate) fn plan(&self, z: Option<f64>, tolerance: f64) -> Vec<Vec<P2>> {
        let mut spans = Vec::new();
        for region in &*self.regions {
            if let Some(z) = z {
                let y = z - self.z;
                let mut xs: Vec<_> = std::iter::once(&region.outer)
                    .chain(&region.holes)
                    .flat_map(|r| geom::ring_edges(r))
                    .filter(|(a, b)| (a.1 <= y) != (b.1 <= y))
                    .map(|(a, b)| a.0 + (b.0 - a.0) * ((y - a.1) / (b.1 - a.1)))
                    .collect();
                xs.sort_by(f64::total_cmp);
                spans.extend(xs.as_chunks::<2>().0.iter().map(|&[lo, hi]| (lo, hi)));
            } else {
                spans.push(radial_extent(&region.outer));
            }
        }
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut united: Vec<(f64, f64)> = Vec::new();
        for (lo, hi) in spans.into_iter().filter(|(lo, hi)| hi - lo > 1e-8) {
            if let Some(last) = united.last_mut().filter(|p| p.1 >= lo - 1e-8) {
                last.1 = last.1.max(hi);
            } else {
                united.push((lo, hi));
            }
        }
        let [first, last] = self.limits();
        let side = |x: f64| {
            let r = self.radius_at(x);
            let max_step = (4.0 * (tolerance / (2.0 * r)).sqrt().min(1.0).asin()).min(5_f64.to_radians());
            let n = ((last - first) / max_step).ceil().clamp(1.0, 2048.0) as u32;
            let mut points = Vec::with_capacity(n as usize + 3);
            let at = |(p, v): (P2, P2)| p + v * x;
            points.push(at(self.ends[0]));
            if let Some(frame) = self.transition[0] {
                points.push(at(frame));
            }
            points.extend((1..n).map(|i| self.center + self.radial(first + (last - first) * (f64::from(i) / f64::from(n))) * r));
            if let Some(frame) = self.transition[1] {
                points.push(at(frame));
            }
            points.push(at(self.ends[1]));
            points
        };
        united.into_iter().map(|(lo, hi)| side(lo).into_iter().chain(side(hi).into_iter().rev()).collect()).collect()
    }

    /// The profile cut by a vertical plane, in (along the section, height). Each half of the section line on either
    /// side of the nearest point to the center maps monotonically to the profile's radial coordinate.
    pub(crate) fn section(&self, p: P2, u: P2, len: f64) -> Vec<Vec<P2>> {
        let delta = self.center - p;
        let nearest = delta.dot(u);
        let distance = delta.dot(u.perp()).abs();
        let [first, last] = self.limits();
        let mut stations = vec![0.0, len];
        stations.extend(
            std::iter::once(nearest)
                .chain([first, last].into_iter().filter_map(|turn| {
                    let radial = self.radial(turn);
                    let det = u.cross(radial);
                    (det.abs() > 1e-12).then(|| delta.cross(radial) / det)
                }))
                .filter(|&t| t > 0.0 && t < len),
        );
        stations.sort_by(f64::total_cmp);
        let x_at = |t: f64| ((t - nearest).hypot(distance) - self.radius) * self.sweep.signum();
        let mut cuts = Vec::new();
        for bracket in stations.windows(2) {
            let (a, b) = (bracket[0], bracket[1]);
            let mid = (a + b) * 0.5;
            let turn = self.turn(self.angle(p + u * mid));
            if b - a <= 1e-8 || turn < first - 1e-10 || turn > last + 1e-10 {
                continue;
            }
            let (x0, x1) = (x_at(a), x_at(b));
            let (lo, hi) = (x0.min(x1), x0.max(x1));
            let at = |q: P2| {
                let r = self.radius_at(q.0);
                let along = ((r - distance) * (r + distance)).max(0.0).sqrt();
                P2((nearest + (mid - nearest).signum() * along).clamp(a, b), q.1 + self.z)
            };
            let map_ring = |ring: &[P2]| {
                let ring = geom::clip(&geom::clip(ring, |q| q.0 - lo), |q| hi - q.0);
                let mut out = Vec::with_capacity(ring.len());
                let mut remaining = 4096;
                for (p, q) in geom::ring_edges(&ring) {
                    let (p_at, q_at) = (at(p), at(q));
                    out.push(p_at);
                    if (p.0 - q.0).abs() > 1e-10 && (p.1 - q.1).abs() > 1e-10 {
                        subdivide(&mut out, (p, p_at), (q, q_at), &at, &x_at, 0, &mut remaining);
                    }
                }
                out.dedup_by(|a, b| a.dist(*b) < 1e-8);
                out
            };
            for region in &*self.regions {
                let (min, max) = radial_extent(&region.outer);
                if max <= lo || min >= hi {
                    continue;
                }
                // A vertical clip can split a concave profile into separate regions.
                let outer = if min < lo || max > hi { walls::convex_pieces(&region.outer) } else { vec![region.outer.clone()] };
                let mut rings: Vec<_> = outer.iter().map(|r| map_ring(r)).filter(|r| r.len() >= 3 && geom::area(r).abs() > 1e-6).collect();
                for hole in &region.holes {
                    let (min, max) = radial_extent(hole);
                    if max <= lo || min >= hi {
                        continue;
                    }
                    let pieces = if min < lo || max > hi { walls::convex_pieces(hole) } else { vec![hole.clone()] };
                    for piece in pieces {
                        let hole = map_ring(&piece);
                        if hole.len() >= 3 && geom::area(&hole).abs() > 1e-6 {
                            rings = walls::minus(&rings, &hole);
                        }
                    }
                }
                cuts.extend(rings);
            }
        }
        for (i, end) in self.transition.iter().enumerate() {
            let Some(frame) = end else { continue };
            let pair = |(p, x): (P2, P2)| ([p.0, p.1, self.z], [x.0, x.1, 0.0]);
            let (a, b) = (pair(self.ends[i]), pair(*frame));
            let (a, b) = if i == 0 { (a, b) } else { (b, a) };
            if let Ok(tris) = crate::family::forms::sweep_run(&self.regions, a, b, [0.0, 0.0, 1.0]) {
                cuts.extend(view3d::slice(&tris, p, u, len).unwrap_or_default());
            }
        }
        cuts
    }
}

/// A sloping profile edge curves in an oblique section. Sample it in section coordinates to resolve the curve near a tangent.
fn subdivide(
    out: &mut Vec<P2>,
    (a, p): (P2, P2),
    (b, q): (P2, P2),
    at: &impl Fn(P2) -> P2,
    x_at: &impl Fn(f64) -> f64,
    depth: u8,
    remaining: &mut usize,
) {
    if depth >= 8 || *remaining == 0 {
        return;
    }
    let mid = (p + q) * 0.5;
    let x = x_at(mid.0);
    let local = a + (b - a) * ((x - a.0) / (b.0 - a.0));
    let curve = at(local);
    if (curve.1 - mid.1).abs() > 0.01 {
        *remaining -= 1;
        subdivide(out, (a, p), (local, curve), at, x_at, depth + 1, remaining);
        out.push(curve);
        subdivide(out, (local, curve), (b, q), at, x_at, depth + 1, remaining);
    }
}
