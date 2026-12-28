//! Trim/Extend for the curves that aren't a line or an arc: where one meets another, and what is left of it cut or run on
//! to there. Part of an ellipse runs on round its ellipse; a spline runs on straight, the way it ends; a polyline as its
//! last segment does. Closed curves (a whole ellipse, a circle, a closed polyline) are met, never trimmed.
//!
//! Each curve is what it is drawn as, looked at in chords (`Curve::samples`), and what it runs on along past its ends.
//! The crossings are first found on the chords, through a tree of boxes when both are chords, and only the one wanted is
//! worked out exactly, so a spline of ten thousand points costs no more than drawing it a few times.

use super::{Along, along, crossings};
use crate::curves::{Curve, FLAT};
use crate::geom::{self, P2};
use crate::model::TOL;
use crate::sketch::Boxes;

/// How close two curves come, mm, to be taken as touching there.
const TOUCH: f64 = 1e-4;

/// How many crossings are worked out exactly before giving up: a rough one may be two curves passing close by.
const TRIES: usize = 64;

/// A curve as it is looked at for crossings.
struct Course {
    /// The curve its chords are of: a partial ellipse's whole one. None for a line or an arc, all of it in `on`.
    body: Option<(Curve, Vec<(f64, P2)>)>,
    /// How much of the body's domain is drawn, from its start.
    drawn: f64,
    /// What it runs on along: the line or circle, and what of it counts.
    on: Vec<(Along, Part)>,
}

/// What of a line or a circle counts as a curve's.
enum Part {
    /// All of it, drawn where it is within [`TOL`] of the curve.
    All(Curve),
    /// What is past `.0`, going `.1`.
    Past(P2, P2),
    /// What is off the arc: a polyline's last segment run on round its circle.
    Off(Curve),
}

impl Part {
    /// Whether `p`, on it, counts, and whether it is drawn there.
    fn holds(&self, p: P2) -> Option<bool> {
        match self {
            Part::All(c) => Some(c.dist(p) <= TOL.max(2.0 * FLAT)),
            Part::Past(end, way) => ((p - *end).dot(*way) > 0.0).then_some(false),
            Part::Off(arc) => (arc.dist(p) > 2.0 * FLAT).then_some(false),
        }
    }
}

impl Course {
    fn of(c: &Curve) -> Course {
        if let Some(a) = along(c) {
            return Course { body: None, drawn: 0.0, on: vec![(a, Part::All(c.clone()))] };
        }
        let (t0, t1) = c.domain();
        let mut on = Vec::new();
        let body = match c {
            Curve::Circle { centre, radius } => {
                return Course { body: None, drawn: 0.0, on: vec![(Along::Circle(*centre, *radius), Part::All(c.clone()))] };
            }
            // The whole ellipse, from where the part starts, so that its start is a point of it as given.
            Curve::Ellipse { centre, radii, angle, span: Some(_) } => {
                Curve::Ellipse { centre: *centre, radii: *radii, angle: *angle, span: Some([t0, t0 + 360.0]) }
            }
            Curve::Spline { .. } | Curve::Fit { .. } => {
                let (a, b) = (c.tangent(t0) * -1.0, c.tangent(t1));
                on.push((Along::Line(c.start(), c.start() + a), Part::Past(c.start(), a)));
                on.push((Along::Line(c.end(), c.end() + b), Part::Past(c.end(), b)));
                c.clone()
            }
            Curve::Poly { closed: false, .. } => {
                for (last, end, way) in [(segment(c, false), c.start(), c.tangent(t0) * -1.0), (segment(c, true), c.end(), c.tangent(t1))] {
                    match last.as_ref().and_then(along) {
                        Some(l @ Along::Line(..)) => on.push((l, Part::Past(end, way))),
                        Some(o) => on.extend(last.map(|arc| (o, Part::Off(arc)))),
                        None => {}
                    }
                }
                c.clone()
            }
            _ => c.clone(),
        };
        let samples = body.samples();
        Course { body: Some((body, samples)), drawn: t1, on }
    }

    /// Whether the body is drawn at `t`.
    fn draws(&self, t: f64) -> bool {
        t <= self.drawn + 1e-6 || matches!(&self.body, Some((c @ Curve::Ellipse { .. }, _)) if t >= c.domain().1 - 1e-6)
    }
}

/// The first or the last segment of an open polyline.
fn segment(c: &Curve, last: bool) -> Option<Curve> {
    let Curve::Poly { points, arcs, closed: false } = c else { return None };
    let i = if last { points.len().checked_sub(2)? } else { 0 };
    Some(Curve::arc(*points.get(i)?, *points.get(i + 1)?, arcs.get(i).copied().unwrap_or(0.0)))
}

/// A crossing as first found: about where, how many of the two curves aren't drawn there, and how to work it out.
struct Rough {
    at: P2,
    off: usize,
    exact: Exact,
}

enum Exact {
    /// Two lines or circles: it is exact as found.
    Found,
    /// The body of the first curve (or the second) from `t` to `t` with a line or a circle: across it, or touching it.
    One { first: bool, from: f64, to: f64, with: Along, touch: bool },
    /// Both bodies, about these parameters.
    Both(f64, f64),
}

/// How far `p` is from a line or a circle, less than 0 on one side of it.
fn off(a: Along, p: P2) -> f64 {
    match a {
        Along::Line(q, r) => (r - q).unit().cross(p - q),
        Along::Circle(o, r) => o.dist(p) - r,
    }
}

/// Where two curves meet, one of them at least no line or arc: see [`super::meet`].
pub(super) fn meet(a: &Curve, b: &Curve, near: P2) -> Option<P2> {
    // A curve doesn't meet itself, as a line doesn't.
    if a == b || !(a.check("").is_ok() && b.check("").is_ok() && near.is_finite()) {
        return None;
    }
    let (ca, cb) = (Course::of(a), Course::of(b));
    let mut found: Vec<Rough> = Vec::new();
    for (ga, pa) in &ca.on {
        for (gb, pb) in &cb.on {
            for at in crossings(*ga, *gb) {
                if let (Some(da), Some(db)) = (pa.holds(at), pb.holds(at)) {
                    found.push(Rough { at, off: usize::from(!da) + usize::from(!db), exact: Exact::Found });
                }
            }
        }
    }
    with_body(&ca, &cb, true, &mut found);
    with_body(&cb, &ca, false, &mut found);
    bodies(&ca, &cb, &mut found);
    found.retain(|r| r.at.is_finite());
    found.sort_by(|x, y| x.off.cmp(&y.off).then(x.at.dist(near).total_cmp(&y.at.dist(near))));
    let x = found.iter().take(TRIES).find_map(|r| exact(&ca, &cb, r))?;
    // An end the crossing is at is the end as given: an arch's springing point, not a hair from it.
    let ends = [a, b].into_iter().filter(|c| !c.is_closed()).flat_map(|c| [c.start(), c.end()]);
    Some(ends.min_by(|p, q| p.dist(x).total_cmp(&q.dist(x))).filter(|p| p.dist(x) <= 1e-3).unwrap_or(x))
}

/// Where the chords of `c` cross what `other` runs along, or come so close to it that the curve may touch it.
fn with_body(c: &Course, other: &Course, first: bool, found: &mut Vec<Rough>) {
    let Some((_, samples)) = &c.body else { return };
    for (g, part) in &other.on {
        let d: Vec<f64> = samples.iter().map(|(_, p)| off(*g, *p)).collect();
        let mut push = |i: usize, j: usize, at: P2, touch: bool| {
            let (from, to) = (samples[i].0, samples[j].0);
            if let Some(drawn) = part.holds(at) {
                let on = c.draws(from) || c.draws(to);
                found.push(Rough {
                    at,
                    off: usize::from(!on) + usize::from(!drawn),
                    exact: Exact::One { first, from, to, with: *g, touch },
                });
            }
        };
        for i in 1..d.len() {
            if (d[i - 1] < 0.0) != (d[i] < 0.0) {
                let k = d[i - 1] / (d[i - 1] - d[i]);
                push(i - 1, i, samples[i - 1].1 + (samples[i].1 - samples[i - 1].1) * k, false);
            }
            // Nearer it than on either side (an end has one side), without crossing: chords lie within FLAT of the curve.
            let nearer = |j: Option<&f64>| j.is_none_or(|e| (*e < 0.0) == (d[i] < 0.0) && d[i].abs() <= e.abs());
            if d[i].abs() <= 4.0 * FLAT && nearer(d.get(i - 1)) && nearer(d.get(i + 1)) {
                push(i - 1, (i + 1).min(d.len() - 1), samples[i].1, true);
            }
        }
        if d.first().zip(d.get(1)).is_some_and(|(a, b)| a.abs() <= 4.0 * FLAT && a.abs() <= b.abs() && (*a < 0.0) == (*b < 0.0)) {
            push(0, 1, samples[0].1, true);
        }
    }
}

/// Where the chords of the two bodies cross.
fn bodies(ca: &Course, cb: &Course, found: &mut Vec<Rough>) {
    let (Some((_, sa)), Some((_, sb))) = (&ca.body, &cb.body) else { return };
    let boxes = |s: &[(f64, P2)]| -> Vec<[f64; 4]> {
        // A hair bigger than its chord, as the curve is.
        let round = |(p, q): (P2, P2)| [p.0.min(q.0) - FLAT, p.1.min(q.1) - FLAT, p.0.max(q.0) + FLAT, p.1.max(q.1) + FLAT];
        s.windows(2).map(|w| round((w[0].1, w[1].1))).collect()
    };
    let mut all = boxes(sa);
    let n = all.len();
    all.extend(boxes(sb));
    let mut work = 0;
    // Too tangled to look all through: what was found so far.
    let _ = Boxes::new(all).pairs(&mut work, |i, j| {
        let (i, j) = (i.min(j), i.max(j));
        if i < n && j >= n {
            let ((ta, a), (ua, b)) = (sa[i], sa[i + 1]);
            let ((tb, p), (ub, q)) = (sb[j - n], sb[j - n + 1]);
            let at = geom::crossing(a, b, p, q).map(|k| a + (b - a) * k);
            // Or an end of one on the other.
            let ends = || {
                [(a, p, q), (b, p, q), (p, a, b), (q, a, b)].into_iter().find(|(e, u, v)| geom::dist_to_segment(*e, *u, *v) <= 2.0 * FLAT)
            };
            if let Some(at) = at.or_else(|| ends().map(|(e, ..)| e)) {
                let (ka, kb) = (geom::param_on_segment(at, a, b).clamp(0.0, 1.0), geom::param_on_segment(at, p, q).clamp(0.0, 1.0));
                let (ta, tb) = (ta + (ua - ta) * ka, tb + (ub - tb) * kb);
                let off = usize::from(!ca.draws(ta)) + usize::from(!cb.draws(tb));
                found.push(Rough { at, off, exact: Exact::Both(ta, tb) });
            }
        }
        true
    });
}

/// A crossing worked out on the curves themselves: None when they only pass close by there.
fn exact(ca: &Course, cb: &Course, r: &Rough) -> Option<P2> {
    match r.exact {
        Exact::Found => Some(r.at),
        Exact::One { first, from, to, with, touch } => {
            let (c, _) = if first { ca } else { cb }.body.as_ref()?;
            let d = |t: f64| off(with, c.at(t));
            let (mut lo, mut hi) = (from, to);
            if touch {
                // Where it is nearest.
                let g = 0.618_033_988_749_895;
                for _ in 0..60 {
                    let (m, n) = (hi - (hi - lo) * g, lo + (hi - lo) * g);
                    if d(m).abs() < d(n).abs() { hi = n } else { lo = m }
                }
                let t = [from, to, (lo + hi) / 2.0].into_iter().min_by(|a, b| d(*a).abs().total_cmp(&d(*b).abs()))?;
                return (d(t).abs() <= TOUCH).then(|| c.at(t));
            }
            let below = d(lo) < 0.0;
            for _ in 0..60 {
                let m = (lo + hi) / 2.0;
                if (d(m) < 0.0) == below { lo = m } else { hi = m }
            }
            Some(c.at((lo + hi) / 2.0))
        }
        Exact::Both(mut t, mut u) => {
            let ((a, _), (b, _)) = (ca.body.as_ref()?, cb.body.as_ref()?);
            let (da, db) = (a.domain(), b.domain());
            // Newton's steps on both, by how each runs there.
            let rate = |c: &Curve, t: f64, (lo, hi): (f64, f64)| {
                let h = (hi - lo) * 1e-6;
                let (p, q) = ((t - h).max(lo), (t + h).min(hi));
                (c.at(q) - c.at(p)) * (1.0 / (q - p))
            };
            for _ in 0..30 {
                let gap = b.at(u) - a.at(t);
                if gap.length() <= 1e-10 {
                    break;
                }
                let (va, vb) = (rate(a, t, da), rate(b, u, db));
                let det = va.cross(vb);
                if det.abs() <= 1e-12 * va.length() * vb.length() {
                    break;
                }
                t = (t + gap.cross(vb) / det).clamp(da.0, da.1);
                u = (u + gap.cross(va) / det).clamp(db.0, db.1);
            }
            let (p, q) = (a.at(t), b.at(u));
            // Where it was seen, and not another crossing the steps went off to.
            if p.dist(q) > TOUCH || p.dist(r.at) > 10.0 * TOL.max(FLAT) {
                return None;
            }
            // Lying along one another there, to one side or the other, they don't cross, as two lines on one another don't.
            let step = (da.1 - da.0) * 0.01;
            let along = [t - step, t + step].into_iter().filter(|s| (da.0..=da.1).contains(s)).any(|s| b.nearest(a.at(s)).1 <= 1e-5);
            (!along).then_some(p)
        }
    }
}

/// A curve that isn't a line or an arc trimmed or extended to `x`: see [`super::trim_to`].
pub(super) fn trim(c: &Curve, keep: P2, x: P2) -> Option<Curve> {
    if c.is_closed() || !x.is_finite() || !keep.is_finite() {
        return None;
    }
    let made = match c {
        Curve::Ellipse { centre, radii, angle, .. } => {
            let (t0, t1) = c.domain();
            let a = angle.to_radians();
            let (u, w) = (P2(a.cos(), a.sin()), P2(-a.sin(), a.cos()));
            // How far round from its start, degrees, 0 to 360.
            let from = |p: P2| {
                let d = p - *centre;
                let t = ((d.dot(w) / radii[1]).atan2(d.dot(u) / radii[0]).to_degrees() - t0).rem_euclid(360.0);
                if t > 360.0 - 1e-7 { 0.0 } else { t }
            };
            let sweep = t1 - t0;
            let (tk, _) = c.nearest(keep);
            let (tk, tx) = (tk - t0, from(x));
            let span = if x.dist(c.start()) <= 1e-6 || x.dist(c.end()) <= 1e-6 {
                [t0, t1]
            } else if tx < sweep {
                if tk < tx { [t0, t0 + tx] } else { [t0 + tx, t1] }
            } else if 2.0 * tx > sweep + 360.0 {
                // Off it: the end nearer it, round the ellipse, goes on to it.
                [t0 + tx - 360.0, t1]
            } else {
                [t0, t0 + tx]
            };
            Curve::Ellipse { centre: *centre, radii: *radii, angle: *angle, span: Some(span) }
        }
        _ => {
            if x.dist(c.start()) <= 1e-6 || x.dist(c.end()) <= 1e-6 {
                return Some(c.clone());
            }
            let (t0, t1) = c.domain();
            let (tx, d) = c.nearest(x);
            // At an end it is on when it lies beside it, not ahead of it.
            let past = |end: P2, way: P2| (x - end).dot(way) > 1e-6 && (x - end).unit().dot(way) > 0.5;
            let (out0, out1) = (c.tangent(t0) * -1.0, c.tangent(t1));
            if d <= 1e-3 && !(tx >= t1 && past(c.end(), out1)) && !(tx <= t0 && past(c.start(), out0)) {
                let (before, after) = c.split(tx)?;
                let (tk, _) = c.nearest(keep);
                if tk < tx { to_end(before, x) } else { to_end(after?.reversed(), x).reversed() }
            } else {
                // Past the end whose way on it lies on.
                let miss = |end: P2, way: P2| if (x - end).dot(way) > 0.0 { way.cross(x - end).abs() } else { f64::INFINITY };
                let (m0, m1) = (miss(c.start(), out0), miss(c.end(), out1));
                match c {
                    Curve::Poly { .. } => run_on_poly(c, x)?,
                    _ if m1 <= 0.01 && (m1 <= m0 || m0 > 0.01) => c.run_on(x)?,
                    _ if m0 <= 0.01 => c.reversed().run_on(x)?.reversed(),
                    _ => return None,
                }
            }
        }
    };
    made.check("").is_ok().then_some(made)
}

/// `c` with its last point `x`, which it ends a hair from.
fn to_end(mut c: Curve, x: P2) -> Curve {
    if let Curve::Poly { points, .. } | Curve::Fit { points, .. } | Curve::Spline { control: points, .. } = &mut c
        && let Some(p) = points.last_mut()
    {
        *p = x;
    }
    c
}

/// An open polyline with the first or the last of its segments run on to `x`, which lies on what it runs on along.
fn run_on_poly(c: &Curve, x: P2) -> Option<Curve> {
    let miss = |last: bool| segment(c, last).as_ref().and_then(along).map_or(f64::INFINITY, |g| off(g, x).abs());
    let (m0, m1) = (miss(false), miss(true));
    // On both (a U's ends run on along one line): the nearer end.
    let last = if m0 <= 1e-3 && m1 <= 1e-3 { c.end().dist(x) <= c.start().dist(x) } else { m1 <= m0 };
    if m0.min(m1) > 1e-3 {
        return None;
    }
    let c = if last { c.clone() } else { c.reversed() };
    let Curve::Poly { mut points, mut arcs, .. } = c.clone() else { return None };
    let seg = segment(&c, true)?;
    let Curve::Poly { arcs: turn, .. } = super::trim_to(&seg, seg.start(), x)? else { return None };
    *points.last_mut()? = x;
    if let (Some(slot), Some(a)) = (arcs.last_mut(), turn.first()) {
        *slot = *a;
    }
    let made = Curve::Poly { points, arcs, closed: false };
    Some(if last { made } else { made.reversed() })
}
