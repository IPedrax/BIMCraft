//! The shapes Model by Code makes ([`super`]), as plain geometry with no script in it: profiles in a plane, closed solids
//! and flat surfaces, and what moves, turns, mirrors and joins them. A solid is closed and turned out by how it is made:
//! each maker here builds a closed surface (a box, a frustum, a sphere, a profile extruded, turned, lofted or swept, a
//! mesh checked edge by edge), and every operation keeps it so (a move, a turn, a mirror that turns its triangles back, a
//! boolean of closed solids). So whatever a script returns is a solid a section can cut, or a surface it shows as a line.

use crate::csg;
use crate::family::fineness;
use crate::family::forms::{self, MAX_RING};
use crate::family::planes::Frame;
use crate::geom::{P2, Region};
use crate::model::MAX_COORD;
use crate::view3d::{P3, add, cross, dot, mul, sub, unit};

/// The least a size may be, mm: below it a shape has no thickness worth building.
pub const LEAST: f64 = 1e-3;

/// A profile: one outline, counter-clockwise, and its holes, each clockwise, in its own two axes (u and v).
#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub outer: Vec<P2>,
    pub holes: Vec<Vec<P2>>,
}

impl Profile {
    /// A profile of one outline, its points as given: three or more, usable numbers, not crossing itself, with area.
    pub fn ring(points: Vec<P2>) -> Result<Profile, String> {
        Ok(Profile { outer: ring(points, true)?, holes: Vec::new() })
    }

    /// It with `hole` taken out of it: a profile of one outline that lies inside its outline and clear of its other holes.
    pub fn hole(&self, hole: &Profile) -> Result<Profile, String> {
        if !hole.holes.is_empty() {
            return Err("a hole is one outline: this one has holes of its own".into());
        }
        let ring: Vec<P2> = hole.outer.iter().rev().copied().collect();
        if crossing(&self.outer, &ring).is_some() || !ring.iter().all(|p| crate::geom::contains(&self.outer, *p)) {
            return Err("the hole isn't inside the profile's outline: a hole lies wholly within it".into());
        }
        for other in &self.holes {
            if crossing(other, &ring).is_some()
                || ring.iter().any(|p| crate::geom::contains(other, *p))
                || other.iter().any(|p| crate::geom::contains(&ring, *p))
            {
                return Err("the hole overlaps another hole of the profile: holes lie apart".into());
            }
        }
        if self.holes.len() >= 1000 {
            return Err("the profile has 1000 holes already".into());
        }
        let mut out = self.clone();
        out.holes.push(ring);
        Ok(out)
    }

    /// Its points moved by `f`, which is affine; a mirror (`f` turns it over) turns its rings back to run as they should.
    pub fn mapped(&self, flips: bool, f: impl Fn(P2) -> P2) -> Profile {
        let map = |r: &Vec<P2>| -> Vec<P2> {
            let mut out: Vec<P2> = r.iter().map(|p| snap2(f(*p))).collect();
            if flips {
                out.reverse();
            }
            out
        };
        Profile { outer: map(&self.outer), holes: self.holes.iter().map(map).collect() }
    }

    fn region(&self) -> Region {
        Region { outer: self.outer.clone(), holes: self.holes.clone() }
    }

    /// Whether every point of it is a usable number, near enough to the origin.
    pub fn usable(&self) -> bool {
        std::iter::once(&self.outer).chain(&self.holes).flatten().all(|p| usable(p.0) && usable(p.1))
    }
}

fn usable(x: f64) -> bool {
    x.is_finite() && x.abs() <= MAX_COORD
}

/// A coordinate rounded to a billionth of a mm, as a revolve's are, so a quarter turn lands on whole numbers.
fn snap(x: f64) -> f64 {
    (x * 1e9).round() / 1e9 + 0.0
}

fn snap2(p: P2) -> P2 {
    P2(snap(p.0), snap(p.1))
}

fn snap3(p: P3) -> P3 {
    p.map(snap)
}

/// `points` as a ring: its repeats (and a last point back on the first) out, three or more left, each a usable number, with
/// area, not crossing itself; counter-clockwise when `ccw`.
fn ring(points: Vec<P2>, ccw: bool) -> Result<Vec<P2>, String> {
    if points.len() > MAX_RING {
        return Err(format!("it has {} points; an outline may have {MAX_RING}", points.len()));
    }
    if let Some(p) = points.iter().find(|p| !(usable(p.0) && usable(p.1))) {
        return Err(format!("a point of it, ({}, {}), isn't a usable number", p.0, p.1));
    }
    let mut out: Vec<P2> = Vec::with_capacity(points.len());
    for p in points {
        if out.last().is_none_or(|q| q.dist(p) > 1e-6) {
            out.push(p);
        }
    }
    while out.len() > 1 && out.first().zip(out.last()).is_some_and(|(a, b)| a.dist(*b) <= 1e-6) {
        out.pop();
    }
    if out.len() < 3 {
        return Err("an outline needs three points or more, apart".into());
    }
    // Crossing first: a figure eight's two loops cancel, and it has no area for that reason, not for being one line.
    if let Some(at) = crossing(&out, &out) {
        return Err(format!("its outline crosses itself near ({:.1}, {:.1})", at.0, at.1));
    }
    let area = crate::geom::area(&out);
    if area.abs() < 1e-6 {
        return Err("its points lie on one line: an outline needs area".into());
    }
    if (area > 0.0) != ccw {
        out.reverse();
    }
    Ok(out)
}

/// Where an edge of ring `a` crosses an edge of ring `b`, if one does (for `a` the same ring as `b`, two edges that aren't
/// neighbours).
fn crossing(a: &[P2], b: &[P2]) -> Option<P2> {
    let same = std::ptr::eq(a, b);
    let (n, m) = (a.len(), b.len());
    let lo_hi = |p: P2, q: P2| (P2(p.0.min(q.0), p.1.min(q.1)), P2(p.0.max(q.0), p.1.max(q.1)));
    for i in 0..n {
        let (p, q) = (a[i], a[(i + 1) % n]);
        let (lo, hi) = lo_hi(p, q);
        for j in 0..m {
            if same && (j == i || j == (i + 1) % n || (j + 1) % m == i) {
                continue;
            }
            let (r, s) = (b[j], b[(j + 1) % m]);
            let (lo2, hi2) = lo_hi(r, s);
            if lo2.0 > hi.0 + 1e-9 || hi2.0 < lo.0 - 1e-9 || lo2.1 > hi.1 + 1e-9 || hi2.1 < lo.1 - 1e-9 {
                continue;
            }
            if let Some(x) = segments_meet(p, q, r, s) {
                return Some(x);
            }
        }
    }
    None
}

/// Where segment `p`–`q` meets segment `r`–`s`, touching included.
fn segments_meet(p: P2, q: P2, r: P2, s: P2) -> Option<P2> {
    let (d, e) = (q - p, s - r);
    let den = d.cross(e);
    let scale = d.length().max(e.length()).max(1.0);
    if den.abs() <= 1e-12 * scale * scale {
        // Parallel: they meet only if they lie on one line and overlap.
        if (r - p).cross(d).abs() > 1e-9 * scale * scale {
            return None;
        }
        let len = d.dot(d);
        if len <= 0.0 {
            return None;
        }
        let (t0, t1) = ((r - p).dot(d) / len, (s - p).dot(d) / len);
        let (lo, hi) = (t0.min(t1), t0.max(t1));
        return (hi >= -1e-9 && lo <= 1.0 + 1e-9).then(|| p + d * lo.clamp(0.0, 1.0));
    }
    let t = (r - p).cross(e) / den;
    let u = (r - p).cross(d) / den;
    let tol = 1e-9;
    (t >= -tol && t <= 1.0 + tol && u >= -tol && u <= 1.0 + tol).then(|| p + d * t)
}

/// A rectangle from (`x0`, `y0`) to (`x1`, `y1`).
pub fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Result<Profile, String> {
    if (x1 - x0).abs() < LEAST || (y1 - y0).abs() < LEAST {
        return Err(format!("a rectangle {} by {} has no area", (x1 - x0).abs(), (y1 - y0).abs()));
    }
    Profile::ring(vec![P2(x0, y0), P2(x1, y0), P2(x1, y1), P2(x0, y1)])
}

/// The points of an arc round (`cx`, `cy`) of radius `r`, from `from` to `to` degrees (counter-clockwise from +u), its
/// ends included, as many as a curve of its size is drawn with.
pub fn arc(cx: f64, cy: f64, r: f64, from: f64, to: f64) -> Result<Vec<P2>, String> {
    if r < LEAST {
        return Err(format!("an arc's radius is {r}; it needs one of {LEAST} mm or more"));
    }
    let turn = to - from;
    if !turn.is_finite() || turn.abs() < 1e-9 || turn.abs() > 360.0 {
        return Err(format!("an arc turns from {from} to {to} degrees: it turns some, and 360 at most"));
    }
    let steps = fineness::steps(turn.abs(), r).min(MAX_RING);
    Ok((0..=steps)
        .map(|k| {
            let a = (from + turn * k as f64 / steps as f64).to_radians();
            snap2(P2(cx + r * a.cos(), cy + r * a.sin()))
        })
        .collect())
}

/// A circle round (`cx`, `cy`) of radius `r`.
pub fn circle(cx: f64, cy: f64, r: f64) -> Result<Profile, String> {
    let mut pts = arc(cx, cy, r, 0.0, 360.0)?;
    pts.pop();
    Profile::ring(pts)
}

/// A rectangle from (0, 0) to (`w`, `h`) with its corners rounded to radius `r`.
pub fn rounded_rect(w: f64, h: f64, r: f64) -> Result<Profile, String> {
    if w < LEAST || h < LEAST {
        return Err(format!("a rectangle {w} by {h} has no area"));
    }
    if r < 0.0 || 2.0 * r > w.min(h) + 1e-9 {
        return Err(format!("a corner's radius is {r}; it may be up to half the narrower side, {}", w.min(h) / 2.0));
    }
    if r < LEAST {
        return rect(0.0, 0.0, w, h);
    }
    let mut pts = Vec::new();
    for (cx, cy, from) in [(w - r, r, -90.0), (w - r, h - r, 0.0), (r, h - r, 90.0), (r, r, 180.0)] {
        pts.extend(arc(cx, cy, r, from, from + 90.0)?);
    }
    Profile::ring(pts)
}

/// A closed solid's triangles: what a script holds of one, and what each operation makes.
pub type Tris = Vec<[P3; 3]>;

/// `tris` turned out by their signed volume, which must be some: a closed solid's.
pub fn closed(mut tris: Tris) -> Result<Tris, String> {
    if tris.iter().flatten().flatten().any(|x| !usable(*x)) {
        return Err("it reaches past where a model may go".into());
    }
    let v = volume(&tris);
    if !v.is_finite() || v.abs() < 1e-3 {
        return Err("it has no volume".into());
    }
    if v < 0.0 {
        tris.iter_mut().for_each(|t| t.swap(1, 2));
    }
    Ok(tris)
}

/// The volume `tris` enclose, mm³: positive while they face out.
pub fn volume(tris: &[[P3; 3]]) -> f64 {
    tris.iter().map(|[a, b, c]| dot(*a, cross(*b, *c))).sum::<f64>() / 6.0
}

/// A box from the origin to (`x`, `y`, `z`).
pub fn cuboid(x: f64, y: f64, z: f64) -> Result<Tris, String> {
    if x < LEAST || y < LEAST || z < LEAST {
        return Err(format!("a box {x} by {y} by {z}: each size is more than 0"));
    }
    let v = |i: usize, j: usize, k: usize| [[0.0, x][i], [0.0, y][j], [0.0, z][k]];
    let quads = [
        [v(0, 0, 1), v(1, 0, 1), v(1, 1, 1), v(0, 1, 1)],
        [v(0, 0, 0), v(0, 1, 0), v(1, 1, 0), v(1, 0, 0)],
        [v(0, 0, 0), v(1, 0, 0), v(1, 0, 1), v(0, 0, 1)],
        [v(1, 1, 0), v(0, 1, 0), v(0, 1, 1), v(1, 1, 1)],
        [v(0, 1, 0), v(0, 0, 0), v(0, 0, 1), v(0, 1, 1)],
        [v(1, 0, 0), v(1, 1, 0), v(1, 1, 1), v(1, 0, 1)],
    ];
    closed(quads.iter().flat_map(|[a, b, c, d]| [[*a, *b, *c], [*a, *c, *d]]).collect())
}

/// A cylinder (`r2` = `r1`) or a cone (`r2` 0 or another radius) on the origin, `h` up the z axis.
pub fn frustum(r1: f64, r2: f64, h: f64) -> Result<Tris, String> {
    if h < LEAST {
        return Err(format!("its height is {h}: it needs some"));
    }
    if r1 < 0.0 || r2 < 0.0 || r1.max(r2) < LEAST {
        return Err(format!("its radii are {r1} and {r2}: neither less than 0, and one more than 0"));
    }
    let n = fineness::ring(r1.max(r2)).clamp(3, MAX_RING);
    let at = |r: f64, k: usize, z: f64| -> P3 {
        let a = (k % n) as f64 / n as f64 * std::f64::consts::TAU;
        snap3([r * a.cos(), r * a.sin(), z])
    };
    let (base, top) = ([0.0, 0.0, 0.0], [0.0, 0.0, h]);
    let mut tris = Vec::new();
    for k in 0..n {
        let (b0, b1, t0, t1) = (at(r1, k, 0.0), at(r1, k + 1, 0.0), at(r2, k, h), at(r2, k + 1, h));
        if r1 >= LEAST {
            tris.push([base, b1, b0]);
            tris.push([b0, b1, t1]);
        }
        if r2 >= LEAST {
            tris.push([top, t0, t1]);
            tris.push([b0, t1, t0]);
        }
    }
    // A cone's apex: the sides meet in one point, so a side quad is one triangle; above, each pushed its own half.
    if r2 < LEAST {
        tris.retain(|t| !(t[1] == top && t[2] == top));
    }
    if r1 < LEAST {
        tris.retain(|t| !(t[0] == base && t[1] == base));
    }
    closed(tris.into_iter().filter(|t| area(t) > 1e-9).collect())
}

/// A sphere of radius `r` round the origin.
pub fn sphere(r: f64) -> Result<Tris, String> {
    if r < LEAST {
        return Err(format!("its radius is {r}: it needs some"));
    }
    let n = fineness::ring(r).clamp(4, MAX_RING / 2) & !1;
    let m = n / 2;
    let at = |i: usize, k: usize| -> P3 {
        let lat = std::f64::consts::PI * (i as f64 / m as f64 - 0.5);
        let lon = (k % n) as f64 / n as f64 * std::f64::consts::TAU;
        snap3([r * lat.cos() * lon.cos(), r * lat.cos() * lon.sin(), r * lat.sin()])
    };
    let (south, north) = ([0.0, 0.0, -r], [0.0, 0.0, r]);
    let mut tris = Vec::new();
    for k in 0..n {
        tris.push([south, at(1, k + 1), at(1, k)]);
        tris.push([north, at(m - 1, k), at(m - 1, k + 1)]);
        for i in 1..m - 1 {
            let (a, b, c, d) = (at(i, k), at(i, k + 1), at(i + 1, k + 1), at(i + 1, k));
            tris.push([a, b, c]);
            tris.push([a, c, d]);
        }
    }
    closed(tris)
}

fn area(t: &[P3; 3]) -> f64 {
    let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
    dot(n, n).sqrt() / 2.0
}

/// `profile` on the xy plane extruded from `from` to `to` up z.
pub fn extrude(profile: &Profile, from: f64, to: f64) -> Result<Tris, String> {
    if to - from < LEAST {
        return Err(format!("it extrudes from {from} to {to}: the end is above the start"));
    }
    let mesh = super::super::sweep(&[profile.region()], &[], from, to, &Frame::LEVEL)?;
    closed(mesh.tris)
}

/// `profile` drawn on the xz plane (u along x, v up z), turned `angle` degrees round the z axis, counter-clockwise seen
/// from above.
pub fn revolve(profile: &Profile, angle: f64) -> Result<Tris, String> {
    if !(angle > 1e-6 && angle <= 360.0 + 1e-9) {
        return Err(format!("it turns {angle} degrees: more than 0, and 360 at most"));
    }
    let (mesh, _) =
        super::super::revolve(&[profile.region()], &[], [P2(0.0, 0.0), P2(0.0, 1.0)], (0.0, angle.min(360.0)), &Frame::FRONT_BACK)?;
    closed(mesh.tris)
}

/// Profile `a` on the xy plane at height 0 turning into profile `b` at height `h`: one outline each.
pub fn loft(a: &Profile, b: &Profile, h: f64) -> Result<Tris, String> {
    if !a.holes.is_empty() || !b.holes.is_empty() {
        return Err("a loft joins two outlines: its profiles have no holes".into());
    }
    if h < LEAST {
        return Err(format!("its height is {h}: it needs some"));
    }
    let mesh = forms::blend([&a.outer, &b.outer], &[Vec::new(), Vec::new()], (0.0, h), 0, &Frame::LEVEL)?;
    closed(mesh.tris)
}

/// `profile` carried along `path`, a line through points in space: square to it at its start (its u to the right looking
/// along the path, its v up, or +y where the path starts straight up), mitred at each bend. A path whose last point is its
/// first closes, and has no ends.
pub fn sweep(profile: &Profile, path: &[P3]) -> Result<Tris, String> {
    let mut pts: Vec<P3> = Vec::with_capacity(path.len());
    for p in path {
        if p.iter().any(|x| !usable(*x)) {
            return Err(format!("a point of its path, ({}, {}, {}), isn't a usable number", p[0], p[1], p[2]));
        }
        if pts.last().is_none_or(|q| dist(*q, *p) > 1e-6) {
            pts.push(*p);
        }
    }
    let closes = pts.len() > 3 && pts.first().zip(pts.last()).is_some_and(|(a, b)| dist(*a, *b) <= 1e-6);
    if closes {
        pts.pop();
    }
    if pts.len() < 2 {
        return Err("its path needs two points or more, apart".into());
    }
    if pts.len() > MAX_RING {
        return Err(format!("its path has {} points; it may have {MAX_RING}", pts.len()));
    }
    let n = pts.len();
    let segs = if closes { n } else { n - 1 };
    let way: Vec<P3> = (0..segs).map(|i| unit(sub(pts[(i + 1) % n], pts[i]))).collect();
    // The mitre at each point: the plane its ring lies in, square to the way in and the way out.
    let mitre = |k: usize| -> Result<P3, String> {
        let (din, dout) = match (closes, k) {
            (true, _) => (way[(k + segs - 1) % segs], way[k % segs]),
            (false, 0) => (way[0], way[0]),
            (false, k) if k == n - 1 => (way[k - 1], way[k - 1]),
            (false, k) => (way[k - 1], way[k]),
        };
        let m = unit(add(din, dout));
        if dot(m, din) < 0.05 {
            let p = pts[k];
            return Err(format!("its path turns back on itself at ({:.0}, {:.0}, {:.0}): the profile can't follow it", p[0], p[1], p[2]));
        }
        Ok(m)
    };
    let d0 = way[0];
    let up = if d0[2].abs() > 0.999 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] };
    let y0 = unit(sub(up, mul(d0, dot(up, d0))));
    let x0 = cross(d0, y0);
    let mitres: Vec<P3> = (0..n).map(&mitre).collect::<Result<_, _>>()?;
    // Each point of the profile carried along: square to the path at its start, then each station the last one carried
    // along the segment between them onto the next one's mitre.
    let carry = |q: P2| -> Result<Vec<P3>, String> {
        let square = add(add(pts[0], mul(x0, q.0)), mul(y0, q.1));
        let onto = |a: P3, d: P3, at: P3, m: P3| add(a, mul(d, dot(sub(at, a), m) / dot(d, m)));
        let mut out = Vec::with_capacity(n + 1);
        let first = if closes { onto(square, d0, pts[0], mitres[0]) } else { square };
        out.push(first);
        for k in 1..=segs {
            let (d, at, m) = (way[k - 1], pts[k % n], mitres[k % n]);
            let last = out[k - 1];
            let next = onto(last, d, at, m);
            if dot(sub(next, last), d) <= 1e-6 {
                let p = pts[k % n];
                return Err(format!(
                    "its profile is too big for the path's bend at ({:.0}, {:.0}, {:.0}): it would fold over itself",
                    p[0], p[1], p[2]
                ));
            }
            out.push(next);
        }
        if closes && dist(out[segs], out[0]) > 1e-3 {
            return Err("its closed path doesn't lie in one plane, so the profile comes back turned: give it an open path".into());
        }
        Ok(out.into_iter().map(snap3).collect())
    };
    let rings: Vec<&Vec<P2>> = std::iter::once(&profile.outer).chain(&profile.holes).collect();
    let corners: usize = rings.iter().map(|r| r.len()).sum();
    if corners * segs * 2 > crate::family::MAX_TRIANGLES {
        return Err(format!("it would be more than {} triangles", crate::family::MAX_TRIANGLES));
    }
    let mut tris = Vec::new();
    for ring in &rings {
        let carried: Vec<Vec<P3>> = ring.iter().map(|q| carry(*q)).collect::<Result<_, _>>()?;
        let m = ring.len();
        for k in 0..segs {
            // The last station of a closed path is its first.
            let (s, t) = (k, if closes && k + 1 == segs { 0 } else { k + 1 });
            for i in 0..m {
                let j = (i + 1) % m;
                let (a, b, c, d) = (carried[i][s], carried[j][s], carried[j][t], carried[i][t]);
                tris.push([a, c, b]);
                tris.push([a, d, c]);
            }
        }
    }
    if !closes {
        let (points, caps) = super::super::caps(&[profile.region()])?.into_iter().next().unwrap_or_default();
        let ends: Vec<Vec<P3>> = points.iter().map(|q| carry(*q)).collect::<Result<_, _>>()?;
        for [a, b, c] in caps {
            let (Some(pa), Some(pb), Some(pc)) = (ends.get(a), ends.get(b), ends.get(c)) else { continue };
            tris.push([pa[0], pb[0], pc[0]]);
            tris.push([pa[segs], pc[segs], pb[segs]]);
        }
    }
    closed(tris.into_iter().filter(|t| area(t) > 1e-9).collect())
}

fn dist(a: P3, b: P3) -> f64 {
    let d = sub(a, b);
    dot(d, d).sqrt()
}

/// A solid of `points` and `faces` (each three or more of the points by their place, its corners in order round it, fanned
/// into triangles): refused unless it is closed, every edge shared by two faces running it opposite ways, with volume.
pub fn mesh(points: &[P3], faces: &[Vec<usize>]) -> Result<Tris, String> {
    if let Some(p) = points.iter().find(|p| p.iter().any(|x| !usable(*x))) {
        return Err(format!("a point of it, ({}, {}, {}), isn't a usable number", p[0], p[1], p[2]));
    }
    let mut tris = Vec::new();
    let mut edges: std::collections::HashMap<(usize, usize), i32> = std::collections::HashMap::new();
    for (f, face) in faces.iter().enumerate() {
        if face.len() < 3 {
            return Err(format!("face {f} has {} corners; a face has three or more", face.len()));
        }
        if let Some(i) = face.iter().find(|i| **i >= points.len()) {
            return Err(format!("face {f} names point {i}, and there are {} points (counted from 0)", points.len()));
        }
        let mut seen = std::collections::BTreeSet::new();
        if !face.iter().all(|i| seen.insert(*i)) {
            return Err(format!("face {f} names a point twice"));
        }
        for k in 0..face.len() {
            *edges.entry((face[k], face[(k + 1) % face.len()])).or_default() += 1;
        }
        for k in 1..face.len() - 1 {
            tris.push([points[face[0]], points[face[k]], points[face[k + 1]]]);
        }
    }
    if tris.is_empty() {
        return Err("it has no faces".into());
    }
    let open = edges.keys().filter(|(a, b)| !edges.contains_key(&(*b, *a))).count();
    if open > 0 {
        return Err(format!("it isn't closed: {open} edge(s) have a face on one side only; a solid's every edge is shared by two faces"));
    }
    if edges.values().any(|n| *n > 1) {
        return Err("its faces don't all turn the same way, or an edge is shared by more than two: list each face's corners \
                    round it the same way (counter-clockwise seen from outside)"
            .into());
    }
    closed(tris.into_iter().filter(|t| area(t) > 1e-9).collect())
}

/// `profile` as a flat surface on the xz plane (u along x, v up z), facing -y: its triangles.
pub fn surface(profile: &Profile) -> Result<Tris, String> {
    let (points, caps) = super::super::caps(&[profile.region()])?.into_iter().next().unwrap_or_default();
    let at = |i: usize| points.get(i).map(|p| [p.0, 0.0, p.1]);
    let tris: Tris = caps.iter().filter_map(|[a, b, c]| Some([at(*a)?, at(*b)?, at(*c)?])).filter(|t| area(t) > 1e-9).collect();
    if tris.is_empty() {
        return Err("it has no area".into());
    }
    Ok(tris)
}

/// An affine change of the family's space: `m` its matrix (rows), `t` where the origin goes.
#[derive(Clone, Copy, Debug)]
pub struct Affine {
    pub m: [[f64; 3]; 3],
    pub t: P3,
}

impl Affine {
    pub fn moved(x: f64, y: f64, z: f64) -> Affine {
        Affine { m: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], t: [x, y, z] }
    }

    /// Turned `deg` degrees round axis `k` (0 x, 1 y, 2 z), right-handed; a quarter turn exactly.
    pub fn turned(k: usize, deg: f64) -> Affine {
        let (s, c) = sin_cos(deg);
        let m = match k {
            0 => [[1.0, 0.0, 0.0], [0.0, c, -s], [0.0, s, c]],
            1 => [[c, 0.0, s], [0.0, 1.0, 0.0], [-s, 0.0, c]],
            _ => [[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]],
        };
        Affine { m, t: [0.0; 3] }
    }

    pub fn scaled(x: f64, y: f64, z: f64) -> Affine {
        Affine { m: [[x, 0.0, 0.0], [0.0, y, 0.0], [0.0, 0.0, z]], t: [0.0; 3] }
    }

    pub fn at(&self, p: P3) -> P3 {
        snap3(std::array::from_fn(|r| self.m[r][0] * p[0] + self.m[r][1] * p[1] + self.m[r][2] * p[2] + self.t[r]))
    }

    /// Whether it turns a solid inside out: its determinant is less than 0.
    pub fn flips(&self) -> bool {
        let m = &self.m;
        let det = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
        det < 0.0
    }

    /// `tris` changed by it, turned back to face out where it mirrors them; refused where a point lands past what a model
    /// may hold.
    pub fn apply(&self, tris: &[[P3; 3]]) -> Result<Tris, String> {
        let flips = self.flips();
        let out: Tris = tris
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|p| self.at(p));
                if flips { [a, c, b] } else { [a, b, c] }
            })
            .collect();
        if out.iter().flatten().flatten().any(|x| !usable(*x)) {
            return Err("it would reach past where a model may go".into());
        }
        Ok(out)
    }
}

/// The sine and cosine of `deg` degrees, exactly 0 and ±1 at a quarter turn.
pub fn sin_cos(deg: f64) -> (f64, f64) {
    let q = deg / 90.0;
    if (q - q.round()).abs() < 1e-12 {
        return match (q.round() as i64).rem_euclid(4) {
            0 => (0.0, 1.0),
            1 => (1.0, 0.0),
            2 => (0.0, -1.0),
            _ => (-1.0, 0.0),
        };
    }
    deg.to_radians().sin_cos()
}

/// Which boolean: what either fills, what the first fills that the second doesn't, what both fill.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Join,
    Subtract,
    Intersect,
}

/// `a` with `b` by `op`, each a closed solid; refused where nothing is left (or nothing is shared), or where either has
/// more triangles than a boolean takes. The budget is the whole script's.
pub fn boolean(op: Op, a: &[[P3; 3]], b: &[[P3; 3]], meter: &mut csg::Meter) -> Result<Tris, String> {
    let out = match op {
        Op::Join => csg::union(a, b, meter)?,
        Op::Subtract => csg::subtract(a, b, meter)?,
        Op::Intersect => csg::intersect(a, b, meter)?,
    };
    let out: Tris = out.into_iter().filter(|t| area(t) > 1e-9).collect();
    if out.is_empty() || volume(&out).abs() < 1e-3 {
        return Err(match op {
            Op::Join => "they join into nothing".into(),
            Op::Subtract => "nothing is left: what's taken away covers all of it".into(),
            Op::Intersect => "they don't overlap: what both fill is nothing".into(),
        });
    }
    Ok(out)
}
