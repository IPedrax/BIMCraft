//! Distances on the finished face, in the direction in which a sweep runs. A corner's cut can
//! extend the face past a wall's location line. Keep the actual corner for the shared mitre and
//! carry the profile on concentric circles between the ends.

use std::f64::consts::{PI, TAU};

use super::{Face, Id, Index, Model, P2, Region, SweepFace, TOL, Wall, WallSweep, right};
use crate::walls::{self, Axis};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::walls) struct Run(Axis);

impl Run {
    pub(in crate::walls) fn length(self) -> f64 {
        self.0.length()
    }

    pub(in crate::walls) fn is_curved(self) -> bool {
        self.0.arc().is_some()
    }

    pub(in crate::walls) fn tangent(self, t: f64) -> P2 {
        self.0.tangent(t)
    }

    pub(in crate::walls) fn at(self, t: f64) -> P2 {
        if t == 0.0 {
            self.0.start
        } else if t == self.length() {
            self.0.end
        } else {
            self.0.at(t, 0.0)
        }
    }

    /// The station on the untrimmed line or circle, measured from the run's first cap.
    pub(in crate::walls) fn station(self, p: P2) -> f64 {
        let Some((c, r, a, sweep)) = self.0.arc() else {
            return (p - self.0.start).dot(self.tangent(0.0));
        };
        let mid = sweep.abs() * 0.5;
        let theta = (p.1 - c.1).atan2(p.0 - c.0);
        ((sweep.signum() * (theta - a) - mid + PI).rem_euclid(TAU) - PI + mid) * r
    }

    /// Ratio of developed length at profile coordinate x to length on the face.
    pub(super) fn scale(self, x: f64) -> f64 {
        self.0.arc().map_or(1.0, |(_, r, _, sweep)| 1.0 + sweep.signum() * x / r)
    }

    pub(super) fn valid_profile(self, regions: &[Region]) -> bool {
        let Some(r) = self.0.radius() else { return true };
        regions.iter().flat_map(|region| &region.outer).all(|p| r * self.scale(p.0) > TOL)
    }

    pub(super) fn arc(self, from: f64, to: f64) -> Option<(P2, f64, f64, f64)> {
        let (c, r, a, sweep) = self.0.arc()?;
        let turn = sweep.signum() / r;
        Some((c, r, a + from * turn, (to - from) * turn))
    }

    pub(super) fn square(self, t: f64) -> (P2, P2) {
        (self.at(t), right(self.tangent(t)))
    }

    pub(in crate::walls) fn stations(self, from: f64, to: f64) -> Vec<f64> {
        self.0.stations(from, to)
    }

    /// Intersect a plan ray with both sides of the circle, then trim to the actual arc.
    pub(in crate::walls) fn intersections(self, p: P2, d: P2) -> impl Iterator<Item = f64> {
        let roots = self.0.arc().and_then(|(c, r, _, _)| {
            let l2 = d.dot(d);
            if l2 <= 1e-24 {
                return None;
            }
            let t = (c - p).dot(d) / l2;
            let v = p + d * t - c;
            let det = r * r - v.dot(v);
            if det < -1e-8 {
                return None;
            }
            let delta = (det.max(0.0) / l2).sqrt();
            Some([t - delta, t + delta])
        });
        roots.into_iter().flatten().filter(move |t| (-TOL..=self.length() + TOL).contains(&self.station(p + d * *t)))
    }
}

pub(in crate::walls) fn run(m: &Model, id: Id, w: &Wall, s: &WallSweep, index: Option<&Index>) -> Option<Run> {
    run_in_phase(m, id, w, s, index, None)
}

/// [`run`], along the face of the composition in force in `phase` (`None`: the last phase).
pub(in crate::walls) fn run_in_phase(
    m: &Model,
    id: Id,
    w: &Wall,
    s: &WallSweep,
    index: Option<&Index>,
    phase: Option<&str>,
) -> Option<Run> {
    finish_in_phase(m, id, w, s.face, index, phase)
}

pub(super) fn finish(m: &Model, id: Id, w: &Wall, side: SweepFace, index: Option<&Index>) -> Option<Run> {
    finish_in_phase(m, id, w, side, index, None)
}

/// [`finish`] in `phase` (`None`: the last phase).
pub(super) fn finish_in_phase(m: &Model, id: Id, w: &Wall, side: SweepFace, index: Option<&Index>, phase: Option<&str>) -> Option<Run> {
    let exterior = side == SweepFace::Exterior;
    let face = if exterior { Face::ExteriorFinish } else { Face::InteriorFinish };
    let line = walls::face_line_in_phase(m, id, face, 0.0, index, phase)?;
    let (a, b) = (line.start(), line.end());
    if a.dist(b) <= TOL {
        return None;
    }
    let axis = Axis::of(w);
    let Some((c, r, a0, sweep)) = axis.arc() else {
        let (a, b) = if ((b - a).dot(w.end - w.start) >= 0.0) == exterior { (b, a) } else { (a, b) };
        return Some(Run(Axis::new(a, b, 0.0)));
    };
    let radius = r - sweep.signum() * walls::face_offset_in_phase(m, w, face, phase)?;
    if radius <= TOL {
        return None;
    }
    // A joined cap is cut against the tangent. Use its bearing for the arc's extent, choosing
    // the revolution nearest each original end even on major arcs crossing the angle seam.
    let bearing = |p: P2, near: f64| near + ((p.1 - c.1).atan2(p.0 - c.0) - near + PI).rem_euclid(TAU) - PI;
    let start = bearing(a, a0);
    let end = bearing(b, a0 + sweep);
    let turn = end - start;
    if turn * sweep.signum() * radius <= TOL || turn.abs() >= TAU {
        return None;
    }
    let (start, end, angle, turn) = if exterior { (b, a, end, -turn) } else { (a, b, start, turn) };
    Some(Run(Axis { start, end, arc: Some((c, radius, angle, turn)) }))
}
