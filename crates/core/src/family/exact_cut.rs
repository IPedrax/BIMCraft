//! Where a plane cuts a family's exact solids ([`super::exact`]): what a section or a family's plan draws of a form the
//! plane passes through, as lines and arcs read from its recipe rather than chords sliced from its triangles.
//!
//! Exact where the cut is lines and circles: an extrusion cut square to its run (its profile) or along it (rectangles), a
//! revolve cut square to its axis (rings and parts of rings) or through it (its profile, turned). Any other plane (one at an
//! angle to an extrusion, or beside a revolve's axis), a plane lying on a cap or an end face, or one grazing an edge has no
//! exact cut here: the caller draws the mesh's, as before.

use super::exact::{Edge, Exact, Loop, Motion, Profile, Swept, flattened, reversed};
use crate::geom::{self, P2};
use crate::view3d::{P3, add, cross, dot, mul, sub};
use std::f64::consts::TAU;

/// How near square (or parallel) two unit directions must be to be taken as square (parallel): a cosine (a sine).
const SQUARE: f64 = 1e-9;
/// How near a plane may come to a cap, an end face, an axis or an edge it doesn't cut through, mm: nearer, it has no
/// exact cut.
const ON: f64 = 1e-6;
/// The least piece of a region [`Cut::regions`] keeps, mm²: only what rounding leaves.
const LEAST: f64 = 1e-9;

/// A plane: point `origin` on it, and `x` and `y` along it, each a unit long and square to the other. Its point `(u, v)`
/// is `origin + u x + v y`: what a cut's rings are measured in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plane {
    pub origin: P3,
    pub x: P3,
    pub y: P3,
}

impl Plane {
    fn normal(&self) -> P3 {
        cross(self.x, self.y)
    }

    /// Point `p` on it, as `(u, v)`.
    fn on(&self, p: P3) -> P2 {
        let d = sub(p, self.origin);
        P2(dot(d, self.x), dot(d, self.y))
    }

    /// Direction `d` along it.
    fn along(&self, d: P3) -> P2 {
        P2(dot(d, self.x), dot(d, self.y))
    }

    /// How far `p` lies in front of it.
    fn side(&self, p: P3) -> f64 {
        dot(sub(p, self.origin), self.normal())
    }
}

/// What a plane cuts of an exact solid, in the plane's `(u, v)`: the regions its body is cut in, less the regions its cuts
/// are cut in. Each region an outline counter-clockwise and its holes clockwise, of lines and arcs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cut {
    pub body: Vec<Profile>,
    pub minus: Vec<Profile>,
}

impl Cut {
    /// `other` added: both regions, less both cuts. What the solids of one piece (a profile of several loops) cut together.
    pub fn extend(&mut self, other: Cut) {
        self.body.extend(other.body);
        self.minus.extend(other.minus);
    }

    /// Every loop of its body's region, outline and holes alike, within `sag` mm: what a cut is outlined with where it is
    /// one region and nothing is taken from it. None where something is, or where it is several regions, which may share
    /// an edge (a revolve through its axis whose profile touches the axis is cut in two halves along it): the edges of
    /// [`Cut::regions`]' union then.
    pub fn outlines(&self, sag: f64) -> Option<Vec<Vec<P2>>> {
        (self.minus.is_empty() && self.body.len() <= 1)
            .then(|| self.body.iter().flat_map(|p| std::iter::once(&p.outer).chain(&p.holes)).map(|l| flattened(l, sag)).collect())
    }

    /// What it covers, within `sag` mm, as [`crate::view3d::regions`] gives a mesh's cut: rings counter-clockwise and with
    /// no holes, a region with holes (or one a cut takes a bite of) in pieces. Pieces are kept down to [`LEAST`], not the
    /// square millimetre [`crate::walls::minus`] keeps: a hole's or a bite's arc, drawn finely, cuts the region round it
    /// into thin wedges, each of them real.
    pub fn regions(&self, sag: f64) -> Vec<Vec<P2>> {
        let minus = |rings: &[Vec<P2>], hole: &[P2]| crate::walls::minus_within(rings, hole, LEAST);
        let pieces = |p: &Profile| p.holes.iter().fold(vec![flattened(&p.outer, sag)], |pieces, h| minus(&pieces, &flattened(h, sag)));
        let mut out: Vec<Vec<P2>> = self.body.iter().flat_map(&pieces).collect();
        for tool in &self.minus {
            for piece in pieces(tool) {
                out = minus(&out, &piece);
            }
        }
        out.retain(|r| r.len() >= 3 && geom::area(r).abs() > LEAST);
        out
    }
}

impl Exact {
    /// Where `plane` (in the family's axes) cuts it: none where it, or one of its cuts, has no exact cut by that plane.
    pub fn cut(&self, plane: &Plane) -> Option<Cut> {
        let body = self.body.cut(plane)?;
        if body.is_empty() {
            return Some(Cut::default());
        }
        let mut minus = Vec::new();
        for tool in &self.minus {
            minus.extend(tool.cut(plane)?);
        }
        Some(Cut { body, minus })
    }
}

impl Swept {
    /// The regions `plane` cuts it in, each an outline counter-clockwise and its holes clockwise: none where its cut isn't
    /// lines and circles, or the plane lies on a face of it or grazes an edge.
    pub fn cut(&self, plane: &Plane) -> Option<Vec<Profile>> {
        let n = plane.normal();
        let Swept { place, profile, motion } = self;
        let at = |q: P2| add(place.origin, add(mul(place.x, q.0), mul(place.y, q.1)));
        let regions = match *motion {
            Motion::Extrude { along, depth } => {
                let (nx, ny, nz) = (dot(place.x, n), dot(place.y, n), dot(along, n));
                if nx.abs() < SQUARE && ny.abs() < SQUARE {
                    // Square to its run: its profile where the plane crosses it, or nothing.
                    let t = -plane.side(place.origin) / nz;
                    if t.abs() <= ON || (t - depth).abs() <= ON {
                        return None;
                    }
                    if !(0.0..=depth).contains(&t) {
                        return Some(Vec::new());
                    }
                    let to = |q: P2| plane.on(add(at(q), mul(along, t)));
                    vec![mapped(profile, &to)]
                } else if nz.abs() < SQUARE {
                    // Along its run: where the plane's line across the profile lies in it, from one cap to the other.
                    let g = P2(nx, ny);
                    let w = g.perp().unit();
                    let q0 = g * (-plane.side(place.origin) / g.dot(g));
                    let spans = spans(profile, q0, w)?;
                    let corner = |s: f64, t: f64| plane.on(add(at(q0 + w * s), mul(along, t)));
                    spans
                        .into_iter()
                        .map(|(s0, s1)| {
                            let outer = [corner(s0, 0.0), corner(s1, 0.0), corner(s1, depth), corner(s0, depth)]
                                .into_iter()
                                .map(|start| Edge { start, mid: None })
                                .collect();
                            Profile { outer, holes: Vec::new() }
                        })
                        .collect()
                } else {
                    // At an angle: its arcs would be ellipses. Nothing to draw where the plane misses its box.
                    return self.clear_of(plane).then(Vec::new);
                }
            }
            Motion::Revolve { point, dir, angle } => {
                let (a0, axis) = (at(point), add(mul(place.x, dir.0), mul(place.y, dir.1)));
                // The side of the axis the profile lies on: out from it, `out` (in the profile), `radial` (in the family).
                let out = side_of(profile, point, dir)?;
                let radial = add(mul(place.x, out.0), mul(place.y, out.1));
                let whole = angle >= TAU - 1e-9;
                let nd = dot(axis, n);
                // Square to it: the sine between them nought, as an extrusion's square test has it.
                let tilt = cross(axis, n);
                if dot(tilt, tilt).sqrt() < SQUARE {
                    // Square to its axis: a ring (or part of one) for each stretch of the line across the profile, `h` up
                    // the axis, that lies in it.
                    let h = -plane.side(a0) / nd;
                    let spans = spans(profile, point + dir * h, out)?;
                    let middle = plane.on(add(a0, mul(axis, h)));
                    let way = |phi: f64| plane.along(turned(radial, axis, phi));
                    spans.into_iter().map(|(s0, s1)| ring(middle, s0.max(0.0), s1, angle, whole, &way)).collect()
                } else if nd.abs() < SQUARE && plane.side(a0).abs() <= ON {
                    // Through its axis: the profile, turned to each half of the plane the turn reaches.
                    let across = cross(n, axis);
                    let mut out = Vec::new();
                    for w in [across, mul(across, -1.0)] {
                        let phi = dot(cross(radial, w), axis).atan2(dot(radial, w)).rem_euclid(TAU);
                        if !whole && (phi <= ON / 1e3 || (phi - angle).abs() <= ON / 1e3 || TAU - phi <= ON / 1e3) {
                            // On an end face.
                            return None;
                        }
                        if whole || phi < angle {
                            let to = |q: P2| plane.on(add(a0, turned(sub(at(q), a0), axis, phi)));
                            out.push(mapped(profile, &to));
                        }
                    }
                    out
                } else {
                    return None;
                }
            }
        };
        Some(regions.into_iter().map(oriented).collect())
    }

    /// Whether all of it lies on one side of `plane`, by its box: an extrusion's only.
    fn clear_of(&self, plane: &Plane) -> bool {
        let Motion::Extrude { along, depth } = self.motion else { return false };
        let at = |q: P2| add(self.place.origin, add(mul(self.place.x, q.0), mul(self.place.y, q.1)));
        let l = &self.profile.outer;
        let mut sides = Vec::new();
        for (i, e) in l.iter().enumerate() {
            let mut pts = vec![e.start];
            if let Some((c, r, ..)) = e.arc(l[(i + 1) % l.len()].start) {
                pts.extend([c + P2(-r, -r), c + P2(r, -r), c + P2(r, r), c + P2(-r, r)]);
            }
            for p in pts {
                sides.extend([plane.side(at(p)), plane.side(add(at(p), mul(along, depth)))]);
            }
        }
        sides.iter().all(|s| *s > ON) || sides.iter().all(|s| *s < -ON)
    }
}

/// `v` turned `t` radians about unit `u`, right-handed.
fn turned(v: P3, u: P3, t: f64) -> P3 {
    let (s, c) = t.sin_cos();
    add(add(mul(v, c), mul(cross(u, v), s)), mul(u, dot(u, v) * (1.0 - c)))
}

/// `p` taken through `to` (a plane's point for each of the profile's: square, so its arcs stay arcs).
fn mapped(p: &Profile, to: &dyn Fn(P2) -> P2) -> Profile {
    let map = |l: &Loop| l.iter().map(|e| Edge { start: to(e.start), mid: e.mid.map(to) }).collect();
    Profile { outer: map(&p.outer), holes: p.holes.iter().map(map).collect() }
}

/// `p` turned so its outline runs counter-clockwise and its holes clockwise: a plane seen from its back mirrors them.
fn oriented(p: Profile) -> Profile {
    let way = |l: Loop, ccw: bool| if (area(&l) > 0.0) == ccw { l } else { reversed(&l) };
    Profile { outer: way(p.outer, true), holes: p.holes.into_iter().map(|h| way(h, false)).collect() }
}

/// The signed area of `l`, counter-clockwise positive: its corners', and each arc's segment beyond its chord.
pub fn area(l: &Loop) -> f64 {
    let mut a = 0.0;
    for (i, e) in l.iter().enumerate() {
        let (p, q) = (e.start, l[(i + 1) % l.len()].start);
        a += p.cross(q) / 2.0;
        if let Some((_, r, _, t)) = e.arc(q) {
            a += r * r / 2.0 * (t - t.sin());
        }
    }
    a
}

/// The unit direction in a revolve's profile, square to its axis (from `point` along unit `dir`), that the profile lies to:
/// none where it lies both sides of it.
fn side_of(p: &Profile, point: P2, dir: P2) -> Option<P2> {
    let perp = dir.perp();
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    let l = &p.outer;
    for (i, e) in l.iter().enumerate() {
        let end = l[(i + 1) % l.len()].start;
        let mut out = vec![(e.start - point).dot(perp)];
        if let Some((c, r, a0, sweep)) = e.arc(end) {
            // Its farthest either way, where the arc passes them.
            for way in [perp, perp * -1.0] {
                let t = way.1.atan2(way.0);
                if on_arc(t, a0, sweep) {
                    out.push((c + way * r - point).dot(perp));
                }
            }
        }
        for x in out {
            (lo, hi) = (lo.min(x), hi.max(x));
        }
    }
    if lo >= -ON {
        Some(perp)
    } else if hi <= ON {
        Some(perp * -1.0)
    } else {
        None
    }
}

/// Whether angle `t` lies on the arc from `a0` turning `sweep`.
fn on_arc(t: f64, a0: f64, sweep: f64) -> bool {
    let d = ((t - a0) * sweep.signum()).rem_euclid(TAU);
    d <= sweep.abs() + 1e-12 || TAU - d <= 1e-12
}

/// A ring round `middle` from radius `r0` to `r1`, turning `angle` from direction `way(0)`, `way(t)` its direction `t`
/// radians on: a disc where `r0` is nought, two circles a whole turn round.
fn ring(middle: P2, r0: f64, r1: f64, angle: f64, whole: bool, way: &dyn Fn(f64) -> P2) -> Profile {
    let at = |r: f64, t: f64| middle + way(t) * r;
    let circle = |r: f64| {
        vec![Edge { start: at(r, 0.0), mid: Some(at(r, TAU / 4.0)) }, Edge { start: at(r, TAU / 2.0), mid: Some(at(r, 3.0 * TAU / 4.0)) }]
    };
    let inner = r0 > ON;
    if whole {
        return Profile { outer: circle(r1), holes: if inner { vec![circle(r0)] } else { Vec::new() } };
    }
    let mut outer = vec![
        Edge { start: if inner { at(r0, 0.0) } else { middle }, mid: None },
        Edge { start: at(r1, 0.0), mid: Some(at(r1, angle / 2.0)) },
        Edge { start: at(r1, angle), mid: None },
    ];
    if inner {
        outer.push(Edge { start: at(r0, angle), mid: Some(at(r0, angle / 2.0)) });
    }
    Profile { outer, holes: Vec::new() }
}

/// The stretches of the line from `q0` along unit `w` that lie in `p`, as distances along it, in order: none where the line
/// runs along an edge, or comes within [`ON`] of the profile's edge between two crossings (it grazes it).
fn spans(p: &Profile, q0: P2, w: P2) -> Option<Vec<(f64, f64)>> {
    let loops: Vec<&Loop> = std::iter::once(&p.outer).chain(&p.holes).collect();
    let mut at: Vec<f64> = Vec::new();
    for l in &loops {
        for (i, e) in l.iter().enumerate() {
            let (a, b) = (e.start, l[(i + 1) % l.len()].start);
            match e.arc(b) {
                Some((c, r, a0, sweep)) => {
                    let d = q0 - c;
                    let (k, m) = (w.dot(d), d.dot(d) - r * r);
                    let disc = k * k - m;
                    if disc < 0.0 {
                        continue;
                    }
                    let root = disc.sqrt();
                    for s in [-k - root, -k + root] {
                        let q = q0 + w * s - c;
                        if on_arc(q.1.atan2(q.0), a0, sweep) {
                            at.push(s);
                        }
                    }
                }
                None => {
                    let ab = b - a;
                    let den = w.cross(ab);
                    if den.abs() <= 1e-12 * ab.length() {
                        if (a - q0).cross(w).abs() <= ON {
                            return None;
                        }
                        continue;
                    }
                    let t = (a - q0).cross(w) / den;
                    if (-1e-12..=1.0 + 1e-12).contains(&t) {
                        at.push((a - q0).cross(ab) / den);
                    }
                }
            }
        }
    }
    at.sort_by(f64::total_cmp);
    at.dedup_by(|x, y| (*x - *y).abs() <= 1e-9);
    let mut out: Vec<(f64, f64)> = Vec::new();
    for k in at.windows(2) {
        let mid = q0 + w * ((k[0] + k[1]) / 2.0);
        if loops.iter().any(|l| near(l, mid)) {
            return None;
        }
        if winding(&p.outer, mid) != 0 && p.holes.iter().all(|h| winding(h, mid) == 0) {
            match out.last_mut() {
                Some(last) if last.1 == k[0] => last.1 = k[1],
                _ => out.push((k[0], k[1])),
            }
        }
    }
    Some(out)
}

/// Whether `p` lies within [`ON`] of loop `l`.
fn near(l: &Loop, p: P2) -> bool {
    distance(l, p) <= ON
}

/// How far `p` lies from loop `l`: from its nearest side, straight or round.
fn distance(l: &Loop, p: P2) -> f64 {
    (0..l.len())
        .map(|i| {
            let (e, end) = (&l[i], l[(i + 1) % l.len()].start);
            match e.arc(end) {
                Some((c, r, a0, sweep)) => {
                    let q = p - c;
                    if on_arc(q.1.atan2(q.0), a0, sweep) { (q.length() - r).abs() } else { p.dist(e.start).min(p.dist(end)) }
                }
                None => geom::dist_to_segment(p, e.start, end),
            }
        })
        .fold(f64::INFINITY, f64::min)
}

/// What the cross-check measures the recipe by: how far a point lies from a solid's surface.
#[cfg(test)]
impl Swept {
    /// How far `p` (in the family's axes) lies from its surface: its sides and its caps or end faces.
    pub fn distance(&self, p: P3) -> f64 {
        let Swept { place, profile, motion } = self;
        let normal = cross(place.x, place.y);
        // `p` on the profile's plane, how far off it, and how far from the profile's edge.
        let flat = |p: P3| {
            let d = sub(p, place.origin);
            P2(dot(d, place.x), dot(d, place.y))
        };
        let edge = |q: P2| std::iter::once(&profile.outer).chain(&profile.holes).map(|l| distance(l, q)).fold(f64::INFINITY, f64::min);
        let inside = |q: P2| winding(&profile.outer, q) != 0 && profile.holes.iter().all(|h| winding(h, q) == 0);
        // How far `p` is from the profile as a face, where it lies (a part turn's end).
        let face = |p: P3| {
            let (q, off) = (flat(p), dot(sub(p, place.origin), normal).abs());
            if inside(q) { off } else { edge(q).hypot(off) }
        };
        match *motion {
            Motion::Extrude { along, depth } => {
                let q = flat(p);
                let t = dot(sub(p, place.origin), along);
                let past = if t < 0.0 { -t } else { (t - depth).max(0.0) };
                let side = edge(q).hypot(past);
                let cap = |h: f64| if inside(q) { (t - h).abs() } else { edge(q).hypot(t - h) };
                side.min(cap(0.0)).min(cap(depth))
            }
            Motion::Revolve { point, dir, angle } => {
                let a0 = add(place.origin, add(mul(place.x, point.0), mul(place.y, point.1)));
                let axis = add(mul(place.x, dir.0), mul(place.y, dir.1));
                let Some(out) = side_of(profile, point, dir) else { return f64::NAN };
                let radial = add(mul(place.x, out.0), mul(place.y, out.1));
                let d = sub(p, a0);
                let up = dot(d, axis);
                let across = sub(d, mul(axis, up));
                let phi = dot(cross(radial, across), axis).atan2(dot(radial, across)).rem_euclid(TAU);
                let r = dot(across, across).sqrt();
                let side = if angle >= TAU - 1e-9 || phi <= angle { edge(point + dir * up + out * r) } else { f64::INFINITY };
                if angle >= TAU - 1e-9 {
                    return side;
                }
                let end = |t: f64| face(add(a0, turned(d, axis, -t)));
                side.min(end(0.0)).min(end(angle))
            }
        }
    }
}

/// How many times loop `l` winds round `p`, counter-clockwise positive: the turn of each side seen from `p`. An arc's is its
/// chord's from outside its circle; from inside, the direction to a point running along it turns steadily its way, so its
/// turn is the angle between its ends, taken that way round.
fn winding(l: &Loop, p: P2) -> i64 {
    let mut turn = 0.0;
    for (i, e) in l.iter().enumerate() {
        let end = l[(i + 1) % l.len()].start;
        let (a, b) = (e.start - p, end - p);
        let chord = a.cross(b).atan2(a.dot(b));
        turn += match e.arc(end) {
            Some((c, r, _, sweep)) if p.dist(c) < r => {
                if sweep > 0.0 {
                    chord.rem_euclid(TAU)
                } else {
                    -(-chord).rem_euclid(TAU)
                }
            }
            _ => chord,
        };
    }
    (turn / TAU).round() as i64
}
