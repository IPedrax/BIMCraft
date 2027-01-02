//! A Sweep as exact solids: one for each line or arc of its path and each loop of its profile, side by side. A line's is an
//! extrusion square to the path, an arc's a revolve about the arc's centre, true to the arc and not to the chords the
//! triangles follow. Two lines that meet at an angle are each cut by the plane through their corner that halves it
//! ([`Clip`]), where the triangles are mitred too; a joint along one tangent is square to both and needs no cut.
//!
//! The whole Sweep has solids or none has. It has none, and is written as its triangles, where its path is of legs
//! (`sweep.path`, which may leave its plane) or has an ellipse or a spline, where an arc meets its neighbour
//! at an angle (a plane cuts the two in different curves), where its profile reaches an arc's centre or all but uses a
//! line up at its corners, where it runs into itself, or where it makes many solids.

use super::super::forms::{self, FormKind, Path};
use super::super::planes::Frame;
use super::super::{Expr, Family, Form, Val};
use super::{Clip, Edge, Loop, MAX_CHECKS, Motion, Place, Profile, SAG, Swept, drawn, fits, profiles, reversed, rings_meet, traced};
use crate::curves::Curve;
use crate::geom::{self, P2};
use crate::view3d::{P3, add, cross, dot, mul, sub};
use crate::walls::Axis;
use std::collections::BTreeMap;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

/// The most solids one Sweep is written as: past it (a path traced in short lines), its triangles are smaller.
const MAX_SOLIDS: usize = 64;
/// How far an arc's joint may gape or overlap at the profile's edge and still be square, mm: a micron, as near as
/// [`forms::path`] tells two points of a path apart.
const JOINT_GAP: f64 = 1e-3;
/// How far a line's solid runs on past the last of its profile at a corner, mm, for its cut to end it cleanly.
const OVERRUN: f64 = 1.0;
/// The least a line's solid may have left along the inside of its corners, and an arc's between its inside and its centre,
/// mm: less, and it comes to an edge.
const LEAST: f64 = 0.01;

/// One line or arc of a path, the way the path runs, on its host's plane.
#[derive(Clone, Copy, Debug)]
enum Run {
    Line {
        start: P2,
        end: P2,
    },
    /// About `centre`, from angle `from`, turning `turn` (radians, counter-clockwise positive).
    Arc {
        centre: P2,
        radius: f64,
        from: f64,
        turn: f64,
    },
}

impl Run {
    /// The way it runs at its start and at its end.
    fn ways(&self) -> (P2, P2) {
        match *self {
            Run::Line { start, end } => ((end - start).unit(), (end - start).unit()),
            Run::Arc { from, turn, .. } => {
                let way = |a: f64| P2(-a.sin(), a.cos()) * turn.signum();
                (way(from), way(from + turn))
            }
        }
    }
}

/// How a line's solid ends at a corner: `lean`, how far on the corner's plane is for each mm to the right of the path, and
/// the plane's normal, along the path.
#[derive(Clone, Copy, Debug)]
struct Mitre {
    lean: f64,
    normal: P2,
}

/// Sweep `form`'s exact solids on `host` (its axes square), its numbers read by `num`; none where it has none. `given` is the
/// profile family's its `sweep.family` names, in place of its own lines.
pub(super) fn solids<'a>(
    form: &'a Form,
    host: &Frame,
    num: &mut dyn FnMut(&'a Expr) -> Result<f64, String>,
    given: Option<Vec<Profile>>,
) -> Option<Vec<Swept>> {
    // A path of legs (`sweep.path`) may leave the host's plane.
    if form.kind() != FormKind::Sweep || form.sweep.as_ref().is_some_and(|s| !s.path.is_empty()) {
        return None;
    }
    let profiles = match given {
        Some(given) => given,
        None => {
            let lines = &form.sweep.as_ref()?.profile;
            let (regions, _) = forms::profile_loops(lines, "profile", num).ok()?;
            profiles(&traced(lines.iter(), num)?, &regions)?
        }
    };
    let path = forms::path(&form.sketch, num).ok()?;
    let runs = runs(form, &path, num)?;
    if profiles.is_empty() || runs.is_empty() || runs.len().saturating_mul(profiles.len()) > MAX_SOLIDS {
        return None;
    }
    // How far the profile lies to the left (its least x) and to the right of the path, no arc of it further.
    let (lo, hi) = profiles
        .iter()
        .flat_map(|p| drawn(&p.outer))
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p.0 - SAG), hi.max(p.0 + SAG)));
    let ends = joints(&runs, path.closed, (lo, hi))?;
    if overlaps(&runs, &ends, (lo, hi), path.closed) {
        return None;
    }
    let mut out = Vec::with_capacity(runs.len() * profiles.len());
    for (run, ends) in runs.iter().zip(&ends) {
        let (place, motion, clips) = built(run, ends, (lo, hi), host)?;
        out.extend(profiles.iter().map(|p| Swept { place, profile: p.clone(), motion, clips: clips.clone() }));
    }
    Some(out)
}

/// `path` as the lines and arcs of `form`'s sketch it was chained from, each arc through the chain's points to rounding.
fn runs<'a>(form: &'a Form, path: &Path, num: &mut dyn FnMut(&'a Expr) -> Result<f64, String>) -> Option<Vec<Run>> {
    let n = path.points.len();
    let mut out = Vec::new();
    let mut first = 0;
    while let Some(&line) = path.lines.get(first) {
        let len = path.lines[first..].iter().take_while(|l| **l == line).count();
        let corners: Vec<P2> = (first..=first + len).map(|i| path.points[i % n]).collect();
        first += len;
        let (&start, &end) = (corners.first()?, corners.last()?);
        let (centre, radius) = match &form.sketch.get(line)?.curve(num).ok()?.curve {
            Curve::Poly { points, arcs, closed: false } if points.len() == 2 => match arcs.first() {
                Some(t) if *t != 0.0 => {
                    let ax = Axis::new(points[0], points[1], *t);
                    (ax.centre()?, ax.radius()?)
                }
                _ if corners.len() == 2 => {
                    out.push(Run::Line { start, end });
                    continue;
                }
                _ => return None,
            },
            Curve::Circle { centre, radius } => (*centre, *radius),
            _ => return None,
        };
        let scale = radius.max(centre.0.abs()).max(centre.1.abs());
        if corners.iter().any(|p| !fits((p.dist(centre) - radius).abs(), scale)) {
            return None;
        }
        let angle = |p: P2| (p.1 - centre.1).atan2(p.0 - centre.0);
        let from = angle(start);
        let step = (angle(*corners.get(1)?) - from + PI).rem_euclid(TAU) - PI;
        let whole = len == n && path.closed;
        let turn = if whole { TAU } else { ((angle(end) - from) * step.signum()).rem_euclid(TAU) } * step.signum();
        if turn.abs() < 1e-9 {
            return None;
        }
        out.push(Run::Arc { centre, radius, from, turn });
    }
    Some(out)
}

/// Each run's corners at its start and its end, where it has them: none where it is square there. None at all where a joint
/// of an arc isn't along one tangent, or a run has nothing left on the inside of its corners.
fn joints(runs: &[Run], closed: bool, (lo, hi): (f64, f64)) -> Option<Vec<[Option<Mitre>; 2]>> {
    let n = runs.len();
    let reach = lo.abs().max(hi.abs());
    let mut out = vec![[None; 2]; n];
    for k in 0..if closed { n } else { n - 1 } {
        let next = (k + 1) % n;
        let (before, after) = (runs[k].ways().1, runs[next].ways().0);
        let (sin, cos) = (before.cross(after), before.dot(after));
        let lines = matches!((runs[k], runs[next]), (Run::Line { .. }, Run::Line { .. }));
        if cos > 0.0 && sin.abs() * reach <= if lines { 1e-9 } else { JOINT_GAP } {
            continue;
        }
        // As the triangles', no nearer to turning back than they are let.
        if !lines || (before + after).length() < 0.1 {
            return None;
        }
        // Turning left, the plane is further on for what lies to the right: by the tangent of half the turn.
        let lean = sin / (1.0 + cos);
        let normal = (before + after).unit();
        out[k][1] = Some(Mitre { lean, normal });
        // For the next line the same plane is as much further back.
        out[next][0] = Some(Mitre { lean: -lean, normal });
    }
    for (run, ends) in runs.iter().zip(&out) {
        let left = match *run {
            Run::Line { start, end } => {
                let at = |m: &Option<Mitre>, x: f64| m.map_or(0.0, |m| m.lean * x);
                let len = |x: f64| start.dist(end) + at(&ends[1], x) - at(&ends[0], x);
                len(lo).min(len(hi))
            }
            // Turning left, the centre is on the profile's left.
            Run::Arc { radius, turn, .. } => radius + if turn > 0.0 { lo } else { -hi },
        };
        if left < LEAST {
            return None;
        }
    }
    Some(out)
}

/// A run's plane, how it sweeps the profile, and the cuts at its corners.
fn built(run: &Run, ends: &[Option<Mitre>; 2], (lo, hi): (f64, f64), host: &Frame) -> Option<(Place, Motion, Vec<Clip>)> {
    // The profile's axes where the path runs `way`: x to the right, y the host's normal, as `forms::stations` has them.
    let place = |at: P2, way: P2| Place { origin: host.point(at, 0.0), x: host.dir(P2(way.1, -way.0)), y: host.z };
    Some(match *run {
        Run::Line { start, end } => {
            let way = (end - start).unit();
            // Past each corner as far as the outside of the profile goes, and a little.
            let over = |m: &Option<Mitre>, sign: f64| m.map_or(0.0, |m| (sign * m.lean * lo).max(sign * m.lean * hi).max(0.0) + OVERRUN);
            let (before, after) = (over(&ends[0], -1.0), over(&ends[1], 1.0));
            let mut clips = Vec::new();
            for (m, at, sign) in [(&ends[0], start, -1.0), (&ends[1], end, 1.0)] {
                if let Some(m) = m {
                    clips.push(Clip { at: host.point(at, 0.0), out: host.dir(m.normal * sign) });
                }
            }
            let motion = Motion::Extrude { along: host.dir(way), depth: before + start.dist(end) + after };
            (place(start - way * before, way), motion, clips)
        }
        Run::Arc { centre, radius, from, turn } => {
            let place = place(centre + P2(from.cos(), from.sin()) * radius, run.ways().0);
            // The centre is to the left of an arc that turns left. It turns from the host's x toward its y, right-handed
            // about x × y, which is the profile's y or, on a mirrored host, against it.
            let point = P2(-radius * turn.signum(), 0.0);
            let up = dot(cross(host.x, host.y), host.z).signum() * turn.signum();
            (place, Motion::Revolve { point, dir: P2(0.0, up), angle: turn.abs().min(TAU) }, Vec::new())
        }
    })
}

/// Whether what the runs cover of the host's plane (a profile between x `lo` and `hi` along each) overlaps, or all but touches,
/// other than at their joints. Two runs that share a joint lie on either side of its plane: a line all of it, an arc a
/// quarter turn at a time, as they are compared here.
fn overlaps(runs: &[Run], ends: &[[Option<Mitre>; 2]], (lo, hi): (f64, f64), closed: bool) -> bool {
    let mut bands: Vec<Vec<P2>> = Vec::new();
    for (run, ends) in runs.iter().zip(ends) {
        match *run {
            Run::Line { start, end } => {
                let way = (end - start).unit();
                let right = P2(way.1, -way.0);
                let at = |p: P2, m: &Option<Mitre>, x: f64| p + right * x + way * m.map_or(0.0, |m| m.lean * x);
                bands.push(vec![at(start, &ends[0], lo), at(end, &ends[1], lo), at(end, &ends[1], hi), at(start, &ends[0], hi)]);
            }
            Run::Arc { centre, radius, from, turn } => {
                let quarters = (turn.abs() / FRAC_PI_2 - 1e-9).ceil().max(1.0) as usize;
                for q in 0..quarters {
                    let (a, b) = (from + turn * q as f64 / quarters as f64, from + turn * (q + 1) as f64 / quarters as f64);
                    let at = |t: f64, x: f64| centre + P2(t.cos(), t.sin()) * (radius + x * turn.signum());
                    // An annular sector, drawn as a loop with arcs is.
                    let m = (a + b) / 2.0;
                    let arc = |s: f64, x: f64| Edge { start: at(s, x), mid: Some(at(m, x)) };
                    let side = |s: f64, x: f64| Edge { start: at(s, x), mid: None };
                    bands.push(drawn(&vec![arc(a, lo), side(b, lo), arc(b, hi), side(a, hi)]));
                }
            }
        }
    }
    let boxes: Vec<(P2, P2)> = bands
        .iter()
        .map(|b| {
            b.iter().fold((P2(f64::INFINITY, f64::INFINITY), P2(f64::NEG_INFINITY, f64::NEG_INFINITY)), |(lo, hi), p| {
                (P2(lo.0.min(p.0), lo.1.min(p.1)), P2(hi.0.max(p.0), hi.1.max(p.1)))
            })
        })
        .collect();
    let apart = |i: usize, j: usize| {
        let ((a0, a1), (b0, b1)) = (boxes[i], boxes[j]);
        let gap = crate::model::TOL;
        a1.0 + gap < b0.0 || b1.0 + gap < a0.0 || a1.1 + gap < b0.1 || b1.1 + gap < a0.1
    };
    let n = bands.len();
    let mut checks = MAX_CHECKS;
    for i in 0..n {
        for j in i + 2..n {
            if (closed && i == 0 && j == n - 1) || apart(i, j) {
                continue;
            }
            let (a, b) = (&bands[i], &bands[j]);
            let work = a.len().saturating_mul(b.len());
            if work > checks {
                return true;
            }
            checks -= work;
            if rings_meet(a, b) || geom::contains(a, b[0]) || geom::contains(b, a[0]) {
                return true;
            }
        }
    }
    false
}

impl Family {
    /// [`Family::used_profile`] as its lines and arcs: none where it can't be read back as them.
    pub(super) fn used_profile_exact(&self, u: &super::super::profile::ProfileUse, values: &BTreeMap<String, Val>) -> Option<Vec<Profile>> {
        let (family, own, at) = self.profile_used(u, values).ok()?;
        let flexed = family.flexed(&own).ok()?;
        let mut read = std::collections::HashMap::new();
        let mut num = |e| super::super::number(e, &own, &mut read);
        let (regions, _) = forms::profile_loops(&flexed.profile, "profile", &mut num).ok()?;
        let profiles = profiles(&traced(flexed.profile.iter(), &mut num)?, &regions)?;
        let ring = |l: &Loop| -> Loop {
            let l: Loop = l.iter().map(|e| Edge { start: at.point(e.start), mid: e.mid.map(|m| at.point(m)) }).collect();
            // A flip turns it round: walked back, as its triangles' is.
            if at.flip { reversed(&l) } else { l }
        };
        Some(profiles.iter().map(|p| Profile { outer: ring(&p.outer), holes: p.holes.iter().map(ring).collect() }).collect())
    }
}

/// How far from a cut's surface a point must be to be clear of it, mm: more than [`SAG`].
const CLEAR: f64 = 0.1;

impl Swept {
    /// Points all over its boundary: along the sides of its profile at steps from end to end.
    fn witnesses(&self) -> Vec<P3> {
        const STEPS: usize = 8;
        let rings = std::iter::once(&self.profile.outer).chain(&self.profile.holes).map(drawn);
        let flat: Vec<P2> = rings.flat_map(|r| geom::ring_edges(&r).flat_map(|(a, b)| [a, (a + b) * 0.5]).collect::<Vec<_>>()).collect();
        let part = |k: usize| k as f64 / STEPS as f64;
        match self.motion {
            Motion::Extrude { along, depth } => flat
                .iter()
                .flat_map(|q| {
                    let p = self.at(*q);
                    let (from, to) = self.reaches(p, along, depth);
                    (0..=STEPS).map(move |k| add(p, mul(along, from + (to - from) * part(k))))
                })
                .collect(),
            Motion::Revolve { point, dir, angle } => {
                let (o, u) = (self.at(point), self.along(dir));
                flat.iter()
                    .flat_map(|q| {
                        let d = sub(self.at(*q), o);
                        (0..=STEPS).map(move |k| add(o, super::turned(d, u, angle * part(k))))
                    })
                    .collect()
            }
        }
    }

    /// Its profile's outline, then its holes, drawn.
    fn rings(&self) -> Vec<Vec<P2>> {
        std::iter::once(&self.profile.outer).chain(&self.profile.holes).map(drawn).collect()
    }

    /// Whether `p` is in it (true) or out of it (false), by [`CLEAR`]: none where it is too near its surface to say. `rings`
    /// is its profile drawn ([`Swept::rings`]), once for every point asked about.
    fn holds(&self, rings: &[Vec<P2>], p: P3) -> Option<bool> {
        // How far `p` is out past each face it has besides its profile's sides: below none, in.
        let mut past = self.clips.iter().map(|c| dot(sub(p, c.at), c.out)).fold(f64::NEG_INFINITY, f64::max);
        let q = match self.motion {
            Motion::Extrude { along, depth } => {
                let d = sub(p, self.place.origin);
                let t = dot(d, along);
                past = past.max(-t).max(t - depth);
                P2(dot(d, self.place.x), dot(d, self.place.y))
            }
            Motion::Revolve { point, dir, angle } => {
                // Turned back to the profile's plane, on the side of the axis the profile is on.
                let far = self
                    .profile
                    .outer
                    .iter()
                    .map(|e| (e.start - point).dot(dir.perp()))
                    .fold(0.0, |a: f64, b| if b.abs() > a.abs() { b } else { a });
                let across = dir.perp() * if far < 0.0 { -1.0 } else { 1.0 };
                let (u, e) = (self.along(dir), self.along(across));
                let d = sub(p, self.at(point));
                let up = dot(d, u);
                let out = sub(d, mul(u, up));
                let r = dot(out, out).sqrt();
                if angle < TAU {
                    let t = dot(out, cross(u, e)).atan2(dot(out, e)).rem_euclid(TAU);
                    // To the nearer of its two ends, round the axis.
                    past = past.max(r * if t <= angle { -t.min(angle - t) } else { (t - angle).min(TAU - t) });
                }
                point + dir * up + across * r
            }
        };
        if past > CLEAR {
            return Some(false);
        }
        if rings.iter().flat_map(|r| geom::ring_edges(r)).any(|(a, b)| geom::dist_to_segment(q, a, b) <= CLEAR) {
            return None;
        }
        let inside = rings.first().is_some_and(|r| geom::contains(r, q)) && !rings.iter().skip(1).any(|h| geom::contains(h, q));
        if inside && past >= -CLEAR { None } else { Some(inside) }
    }
}

impl super::Exact {
    /// Whether something of it is sure to be left of its cuts: a point of its boundary clear of them all. A reader may
    /// take a difference with nothing left for its first solid whole. Not sure, too, once it takes more than `checks`: a point
    /// held against a side of a cut's profile is one.
    pub(in crate::family) fn left(&self, checks: &mut usize) -> bool {
        if self.minus.is_empty() {
            return true;
        }
        let cuts: Vec<(&Swept, Vec<Vec<P2>>, usize)> = self
            .minus
            .iter()
            .map(|t| {
                let rings = t.rings();
                let sides = rings.iter().map(Vec::len).sum();
                (t, rings, sides)
            })
            .collect();
        for p in self.body.witnesses() {
            let mut clear = true;
            for (t, rings, sides) in &cuts {
                let Some(left) = checks.checked_sub(*sides) else { return false };
                *checks = left;
                if t.holds(rings, p) != Some(false) {
                    clear = false;
                    break;
                }
            }
            if clear {
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
impl super::Exact {
    /// Whether `p` is in what is left of it: none where it is too near a surface to say.
    pub(in crate::family) fn has(&self, p: P3) -> Option<bool> {
        self.minus.iter().try_fold(self.body.holds(&self.body.rings(), p)?, |held, t| Some(held && !t.holds(&t.rings(), p)?))
    }
}
