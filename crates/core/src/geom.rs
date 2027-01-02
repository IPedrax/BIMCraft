//! Plan geometry in millimetres: points, rings, and the planar faces that walls enclose.

use std::ops::{Add, Mul, Sub};

use serde::{Deserialize, Serialize};

/// A plan point or vector in millimetres (x east, y north), written as `[x, y]`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct P2(pub f64, pub f64);

impl Add for P2 {
    type Output = P2;
    fn add(self, o: P2) -> P2 {
        P2(self.0 + o.0, self.1 + o.1)
    }
}
impl Sub for P2 {
    type Output = P2;
    fn sub(self, o: P2) -> P2 {
        P2(self.0 - o.0, self.1 - o.1)
    }
}
impl Mul<f64> for P2 {
    type Output = P2;
    fn mul(self, k: f64) -> P2 {
        P2(self.0 * k, self.1 * k)
    }
}

impl P2 {
    pub fn dot(self, o: P2) -> f64 {
        self.0 * o.0 + self.1 * o.1
    }
    pub fn cross(self, o: P2) -> f64 {
        self.0 * o.1 - self.1 * o.0
    }
    pub fn length(self) -> f64 {
        self.0.hypot(self.1)
    }
    pub fn dist(self, o: P2) -> f64 {
        (self - o).length()
    }
    /// The unit vector along `self` (zero stays zero).
    pub fn unit(self) -> P2 {
        let l = self.length();
        if l > 0.0 { self * (1.0 / l) } else { P2(0.0, 0.0) }
    }
    /// Turned 90° counter-clockwise.
    pub fn perp(self) -> P2 {
        P2(-self.1, self.0)
    }
    pub fn is_finite(self) -> bool {
        self.0.is_finite() && self.1.is_finite()
    }
}

/// A move, a turn, a mirror image or an even scale of the plan, or several of them: what keeps every shape.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Similarity {
    /// A point and where it goes.
    from: P2,
    to: P2,
    /// Where the vector (1, 0) goes, its length the scale.
    turn: P2,
    /// Mirrored in the x axis first.
    mirror: bool,
}

impl Similarity {
    /// Everything stays where it is.
    pub const STILL: Similarity = Similarity { from: P2(0.0, 0.0), to: P2(0.0, 0.0), turn: P2(1.0, 0.0), mirror: false };

    /// The one that takes the first point of each pair to the second, `within` mm: a mirror image or not, as asked. None, where
    /// none does, or the points are one.
    pub fn of(pairs: &[(P2, P2)], mirror: bool, within: f64) -> Option<Similarity> {
        let &(from, to) = pairs.first()?;
        let &(a, b) = pairs.iter().max_by(|x, y| x.0.dist(from).total_cmp(&y.0.dist(from)))?;
        let (d, e) = (Similarity::flipped(a - from, mirror), b - to);
        let long = d.dot(d);
        let turn = P2(e.dot(d) / long, d.cross(e) / long);
        let it = Similarity { from, to, turn, mirror };
        let sound = long > within * within && turn.is_finite() && turn.length() > 1e-6;
        (sound && pairs.iter().all(|(p, q)| it.at(*p).dist(*q) <= within)).then_some(it)
    }

    fn flipped(d: P2, mirror: bool) -> P2 {
        if mirror { P2(d.0, -d.1) } else { d }
    }

    /// Where `p` goes.
    pub fn at(&self, p: P2) -> P2 {
        let d = Similarity::flipped(p - self.from, self.mirror);
        self.to + self.turn * d.0 + self.turn.perp() * d.1
    }

    /// What goes to `q`.
    pub fn back(&self, q: P2) -> P2 {
        let (d, long) = (q - self.to, self.turn.dot(self.turn));
        self.from + Similarity::flipped(P2(d.dot(self.turn) / long, self.turn.cross(d) / long), self.mirror)
    }
}

/// The edges of a closed ring: (p0, p1), (p1, p2) … (pn, p0).
/// Where a rectangle's edges have their grips, at their middles: west, east, south and north (a
/// crop region's in a section: its start, its end, its bottom and its top).
pub fn edge_grips([lo, hi]: [P2; 2]) -> [P2; 4] {
    let mid = (lo + hi) * 0.5;
    [P2(lo.0, mid.1), P2(hi.0, mid.1), P2(mid.0, lo.1), P2(mid.0, hi.1)]
}

/// The rectangle with edge `k` (as [`edge_grips`] orders them) moved to `p`, at least 100 mm across.
pub fn move_edge([lo, hi]: [P2; 2], k: usize, p: P2) -> [P2; 2] {
    match k {
        0 => [P2(p.0.min(hi.0 - 100.0), lo.1), hi],
        1 => [lo, P2(p.0.max(lo.0 + 100.0), hi.1)],
        2 => [P2(lo.0, p.1.min(hi.1 - 100.0)), hi],
        _ => [lo, P2(hi.0, p.1.max(lo.1 + 100.0))],
    }
}

pub fn ring_edges(ring: &[P2]) -> impl Iterator<Item = (P2, P2)> + '_ {
    ring.iter().copied().zip(ring.iter().copied().cycle().skip(1))
}

/// Where the ray from `p` along `dir` first meets one of `edges`, past `p`: none when it meets none.
pub fn ray_hit(p: P2, dir: P2, edges: impl Iterator<Item = (P2, P2)>) -> Option<P2> {
    edges
        .filter_map(|(a, b)| {
            let e = b - a;
            let den = dir.cross(e);
            if den.abs() < 1e-12 {
                return None;
            }
            // p + dir t = a + e u
            let t = (a - p).cross(e) / den;
            let u = (a - p).cross(dir) / den;
            (t > 1e-9 && (-1e-9..=1.0 + 1e-9).contains(&u)).then_some(t)
        })
        .min_by(f64::total_cmp)
        .map(|t| p + dir * t)
}

/// Signed area of a ring (counter-clockwise positive).
pub fn area(ring: &[P2]) -> f64 {
    let Some((&origin, rest)) = ring.split_first() else { return 0.0 };
    // Keep the usual rounding near the origin. Once a product of coordinates can lose
    // a 0.01 mm square, fan the ring about its first corner, as for the centroid below.
    let distance = origin.0.abs().max(origin.1.abs());
    if distance * distance * f64::EPSILON < 0.01 * 0.01 {
        return ring_edges(ring).map(|(a, b)| a.cross(b)).sum::<f64>() / 2.0;
    }
    rest.windows(2).map(|edge| (edge[0] - origin).cross(edge[1] - origin)).sum::<f64>() / 2.0
}

/// The centre of a ring's area; its corners' average when it has none.
pub fn centroid(ring: &[P2]) -> P2 {
    let a = area(ring);
    if a.abs() < 1e-9 {
        let n = ring.len().max(1) as f64;
        return P2(ring.iter().map(|p| p.0).sum::<f64>() / n, ring.iter().map(|p| p.1).sum::<f64>() / n);
    }
    // About the first corner, so far-off coordinates keep their precision.
    let o = ring.first().copied().unwrap_or_default();
    let (x, y) = ring_edges(ring).fold((0.0, 0.0), |(x, y), (p, q)| {
        let (p, q) = (p - o, q - o);
        let c = p.cross(q);
        (x + (p.0 + q.0) * c, y + (p.1 + q.1) * c)
    });
    P2(o.0 + x / (6.0 * a), o.1 + y / (6.0 * a))
}

pub fn perimeter(ring: &[P2]) -> f64 {
    ring_edges(ring).map(|(a, b)| a.dist(b)).sum()
}

/// A point to name the area inside `ring` by: its centroid, or, where that lies outside (an L's notch), the middle of the largest triangle
/// it is cut into.
pub fn middle(ring: &[P2]) -> P2 {
    let c = centroid(ring);
    if contains(ring, c) {
        return c;
    }
    let corners = |t: [usize; 3]| t.map(|i| ring.get(i).copied().unwrap_or_default());
    let largest = triangulate(ring).into_iter().map(corners).max_by(|a, b| area(a).total_cmp(&area(b)));
    largest.map_or(c, |[a, b, c]| (a + b + c) * (1.0 / 3.0))
}

/// Even-odd point in ring.
pub fn contains(ring: &[P2], p: P2) -> bool {
    contains_edges(ring_edges(ring), p)
}

/// Even-odd containment for the edges of a closed section, in any order.
pub(crate) fn contains_edges(edges: impl Iterator<Item = (P2, P2)>, p: P2) -> bool {
    // `(a.1 > p.1) != (b.1 > p.1)` rules out a horizontal edge, so the division is safe.
    edges.filter(|(a, b)| (a.1 > p.1) != (b.1 > p.1) && p.0 < a.0 + (p.1 - a.1) * (b.0 - a.0) / (b.1 - a.1)).count() % 2 == 1
}

/// Whether the line through `a` and `b` runs the way the one through `c` and `d` does, within a
/// thousandth of a radian.
pub fn parallel(a: P2, b: P2, c: P2, d: P2) -> bool {
    (b - a).unit().cross((d - c).unit()).abs() <= 1e-3
}

/// A ring's corners: its points less those on a straight run between their neighbours.
pub fn corners(ring: &[P2]) -> Vec<P2> {
    let n = ring.len();
    let pt = |i: usize| ring.get(i % n.max(1)).copied().unwrap_or_default();
    (0..n)
        .map(|i| (pt(i + n - 1), pt(i), pt(i + 1)))
        .filter(|(a, b, c)| (*b - *a).unit().cross((*c - *b).unit()).abs() > 1e-6)
        .map(|(_, b, _)| b)
        .collect()
}

/// A counter-clockwise ring grown outward by `d`: each edge moved out, the corners where they meet.
pub fn grow(ring: &[P2], d: f64) -> Vec<P2> {
    let n = ring.len();
    let pt = |i: usize| ring.get(i % n.max(1)).copied().unwrap_or_default();
    // An edge moved out: to its right, going counter-clockwise.
    let out = |a: P2, b: P2| {
        let shift = (b - a).unit().perp() * -d;
        (a + shift, b + shift)
    };
    (0..n)
        .map(|i| {
            let ((a, b), (c, e)) = (out(pt(i + n - 1), pt(i)), out(pt(i), pt(i + 1)));
            line_intersection(a, b, c, e).unwrap_or(b)
        })
        .collect()
}

/// The convex hull round `points`, counter-clockwise (Andrew's monotone chain).
pub fn hull(mut points: Vec<P2>) -> Vec<P2> {
    points.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    points.dedup_by(|a, b| a.dist(*b) < 1e-9);
    if points.len() < 3 {
        return points;
    }
    let mut out: Vec<P2> = Vec::with_capacity(points.len() + 1);
    for pass in [false, true] {
        let start = out.len();
        let chain: Box<dyn Iterator<Item = &P2>> = if pass { Box::new(points.iter().rev()) } else { Box::new(points.iter()) };
        for &p in chain {
            while out.len() >= start + 2 && out.get(out.len() - 2).zip(out.last()).is_some_and(|(a, b)| (*b - *a).cross(p - *a) <= 0.0) {
                out.pop();
            }
            out.push(p);
        }
        // Each chain's last point starts the other.
        out.pop();
    }
    out
}

/// A simple ring cut into triangles, as indices into it, each counter-clockwise: ear clipping.
/// A ring that crosses itself gets the ears there are; a point repeated in a row is one corner.
pub fn triangulate(ring: &[P2]) -> Vec<[usize; 3]> {
    let pt = |i: usize| ring.get(i).copied().unwrap_or_default();
    let mut left: Vec<usize> = (0..ring.len()).collect();
    left.dedup_by(|b, a| pt(*a).dist(pt(*b)) < 1e-6);
    if left.len() > 1 && left.first().zip(left.last()).is_some_and(|(a, b)| pt(*a).dist(pt(*b)) < 1e-6) {
        left.pop();
    }
    if area(ring) < 0.0 {
        left.reverse();
    }
    // A corner lying on the edge between its neighbours — a separator's end
    // on a column face, a wall face point along a room boundary — bounds
    // nothing: left in, it is never an ear and blocks the ears beside it.
    let mut k = 0;
    while left.len() > 3 && k < left.len() {
        let n = left.len();
        let (a, b, c) = (pt(left[(k + n - 1) % n]), pt(left[k]), pt(left[(k + 1) % n]));
        if (b - a).cross(c - b).abs() <= 1e-9 && (b - a).dot(c - b) >= 0.0 {
            left.remove(k);
        } else {
            k += 1;
        }
    }
    // Whether `p` is strictly inside the counter-clockwise triangle `a`, `b`,
    // `c`. On its edge does not block an ear: a ring less its holes is one
    // ring bridged to each hole, its bridge corners given twice, and a
    // column standing in a room leaves corners on the boundary's own lines —
    // counting those as inside left no ear at all, and the fill came out a
    // white wedge along the column and the floor shrunk to fragments.
    let inside = |p: P2, a: P2, b: P2, c: P2| (b - a).cross(p - a) > 1e-9 && (c - b).cross(p - b) > 1e-9 && (a - c).cross(p - c) > 1e-9;
    let mut out = Vec::new();
    // ponytail: O(n³) ear clipping, fine for floor outlines; a sweep if outlines grow to thousands of points.
    while left.len() >= 3 {
        let n = left.len();
        let corner = |k: usize| (left[(k + n - 1) % n], left[k], left[(k + 1) % n]);
        let ear = (0..n).find(|&k| {
            let (a, b, c) = corner(k);
            (pt(b) - pt(a)).cross(pt(c) - pt(b)) > 0.0
                && left.iter().all(|&j| j == a || j == b || j == c || !inside(pt(j), pt(a), pt(b), pt(c)))
        });
        let Some(k) = ear else { break };
        let (a, b, c) = corner(k);
        out.push([a, b, c]);
        left.remove(k);
    }
    out
}

/// The part of a ring where `f` is zero or more, side by side (Sutherland-Hodgman): exact for an
/// `f` that's linear, which cuts it along a line.
pub fn clip(ring: &[P2], f: impl Fn(P2) -> f64) -> Vec<P2> {
    let mut kept = Vec::with_capacity(ring.len() + 2);
    for (a, b) in ring_edges(ring) {
        let (fa, fb) = (f(a), f(b));
        if fa >= 0.0 {
            kept.push(a);
        }
        if (fa >= 0.0) != (fb >= 0.0) {
            kept.push(a + (b - a) * (fa / (fa - fb)));
        }
    }
    kept
}

/// The most points of a ring [`without_fins`] looks over.
const FIN_POINTS: usize = 512;

/// `ring` without the edges that run out and straight back over themselves, which clipping a ring that isn't convex leaves
/// ([`clip`]) and which bound nothing: the rings that are left, more than one where such an edge was all that joined two parts.
/// None where it has no such edge, or more than [`FIN_POINTS`] points.
pub fn without_fins(ring: &[P2]) -> Option<Vec<Vec<P2>>> {
    /// How near one another, mm, two points are one, and a point is on an edge.
    const NEAR: f64 = 1e-4;
    if ring.len() > FIN_POINTS {
        return None;
    }
    // Its points, each once, and its edges between them, cut at every point that lies on them.
    let mut points: Vec<P2> = Vec::new();
    let mut at = Vec::with_capacity(ring.len());
    for q in ring {
        let k = points.iter().position(|p| p.dist(*q) <= NEAR).unwrap_or(points.len());
        if k == points.len() {
            points.push(*q);
        }
        at.push(k);
    }
    let mut edges: Vec<(usize, usize)> = Vec::new();
    for (a, b) in at.iter().copied().zip(at.iter().copied().cycle().skip(1)).filter(|(a, b)| a != b) {
        let (Some(&p), Some(&q)) = (points.get(a), points.get(b)) else { continue };
        let along = (q - p).unit();
        let mut on: Vec<(f64, usize)> = points
            .iter()
            .enumerate()
            .filter(|(k, x)| *k != a && *k != b && dist_to_segment(**x, p, q) <= NEAR)
            .map(|(k, x)| ((*x - p).dot(along), k))
            .collect();
        on.sort_by(|x, y| x.0.total_cmp(&y.0));
        let mut from = a;
        for to in on.into_iter().map(|(_, k)| k).chain([b]) {
            edges.push((from, to));
            from = to;
        }
    }
    // One way along a line and the other way back are nothing.
    let mut left: Vec<(usize, usize)> = Vec::with_capacity(edges.len());
    for (a, b) in edges.iter().copied() {
        match left.iter().position(|e| *e == (b, a)) {
            Some(k) => drop(left.swap_remove(k)),
            None => left.push((a, b)),
        }
    }
    if left.len() == edges.len() {
        return None;
    }
    let mut rings = Vec::new();
    while let Some((first, mut to)) = left.pop() {
        let mut from = first;
        let mut round = vec![first];
        while to != first {
            round.push(to);
            let (Some(&p), Some(&q)) = (points.get(from), points.get(to)) else { break };
            let came = q - p;
            // Where two parts meet in a point, the edge that turns the most to the left goes round this one.
            let turn = |k: usize| points.get(k).map_or(f64::NEG_INFINITY, |x| came.cross(*x - q).atan2(came.dot(*x - q)));
            let next = left.iter().enumerate().filter(|(_, e)| e.0 == to).max_by(|a, b| turn(a.1.1).total_cmp(&turn(b.1.1)));
            let Some(k) = next.map(|(k, _)| k) else { break };
            (from, to) = left.swap_remove(k);
        }
        let ring: Vec<P2> = round.iter().filter_map(|k| points.get(*k).copied()).collect();
        // Without the points an edge was cut at.
        let n = ring.len();
        let turns = |i: usize| match (ring.get((i + n - 1) % n), ring.get(i), ring.get((i + 1) % n)) {
            (Some(a), Some(b), Some(c)) => dist_to_segment(*b, *a, *c) > NEAR,
            _ => false,
        };
        let ring: Vec<P2> = (0..n).filter(|i| turns(*i)).filter_map(|i| ring.get(i).copied()).collect();
        if ring.len() >= 3 && area(&ring).abs() > 1e-6 {
            rings.push(ring);
        }
    }
    Some(rings)
}

/// The half-planes of a convex ring, as (point, edge) pairs for which the ring lies to the left, whichever way round it was given.
fn convex_sides(hole: &[P2]) -> Vec<(P2, P2)> {
    let turned: Vec<P2>;
    let hole = if area(hole) < 0.0 {
        turned = hole.iter().rev().copied().collect();
        &turned
    } else {
        hole
    };
    ring_edges(hole).filter(|(a, b)| a.dist(*b) > 0.0).map(|(a, b)| (a, b - a)).collect()
}

/// `ring` less the convex ring `hole`, as convex pieces if `ring` is, side by side (each clipped to outside one of the hole's edges
/// and inside those before it): none when the hole covers it, itself when the hole misses it.
pub fn subtract_convex(ring: &[P2], hole: &[P2]) -> Vec<Vec<P2>> {
    let sides = convex_sides(hole);
    if sides.is_empty() {
        return vec![ring.to_vec()];
    }
    let mut pieces = Vec::new();
    // What lies inside the sides before this one, narrowing as the sides go.
    let mut inside = ring.to_vec();
    for (a, d) in &sides {
        let left = |q: P2| d.cross(q - *a);
        let out = clip(&inside, |q| -left(q));
        if out.len() >= 3 && area(&out).abs() > 0.0 {
            pieces.push(out);
        }
        inside = clip(&inside, left);
        if inside.len() < 3 {
            break;
        }
    }
    // A hole that misses the ring cut nothing out of it: the first side took it all as outside, or the pieces are the ring in two.
    if inside.len() < 3 || area(&inside).abs() <= 0.0 {
        return vec![ring.to_vec()];
    }
    pieces
}

/// The stretch of a→b inside the convex ring of `sides` ([`convex_sides`]), as fractions of its length: where it is on the left of
/// every side. None where it misses the ring.
fn stretch_inside(sides: &[(P2, P2)], a: P2, b: P2) -> Option<(f64, f64)> {
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for (p, d) in sides {
        let (fa, fb) = (d.cross(a - *p), d.cross(b - *p));
        if fa < 0.0 && fb < 0.0 {
            return None;
        }
        if fa < 0.0 {
            t0 = t0.max(fa / (fa - fb));
        } else if fb < 0.0 {
            t1 = t1.min(fa / (fa - fb));
        }
    }
    (t0 < t1).then_some((t0, t1))
}

/// The parts of the polyline `line` under the convex rings `covers`, each a polyline: rings that meet cover as one, and what runs
/// along the outer edge of what they cover, within `edge` of it, isn't under it.
pub fn line_under_convex(line: &[P2], covers: &[&[P2]], edge: f64) -> Vec<Vec<P2>> {
    let covers: Vec<_> = covers.iter().map(|c| convex_sides(c)).collect();
    // The stretches of a→b under any ring, in order, those that meet joined.
    let under = |a: P2, b: P2, gap: f64| -> Vec<(f64, f64)> {
        let mut all: Vec<(f64, f64)> = covers.iter().filter_map(|sides| stretch_inside(sides, a, b)).collect();
        all.sort_by(|x, y| x.0.total_cmp(&y.0));
        let mut out: Vec<(f64, f64)> = Vec::new();
        for (t0, t1) in all {
            match out.last_mut() {
                Some((_, end)) if t0 <= *end + gap => *end = end.max(t1),
                _ => out.push((t0, t1)),
            }
        }
        out
    };
    let mut out: Vec<Vec<P2>> = Vec::new();
    for w in line.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = a.dist(b);
        if !(len.is_finite() && len > 0.0) {
            continue;
        }
        // Under what covers it on both sides: along an outer edge, one side is clear.
        let (side, gap) = ((b - a).perp() * (edge / len), edge / len);
        let right = under(a - side, b - side, gap);
        for (l0, l1) in under(a + side, b + side, gap) {
            for (r0, r1) in &right {
                let (t0, t1) = (l0.max(*r0), l1.min(*r1));
                if t0 >= t1 {
                    continue;
                }
                let (p, q) = (a + (b - a) * t0, a + (b - a) * t1);
                match out.last_mut() {
                    Some(run) if run.last().is_some_and(|last| last.dist(p) <= 1e-6) => run.push(q),
                    _ => out.push(vec![p, q]),
                }
            }
        }
    }
    out
}

/// The parts of the polyline `line` outside the convex ring `hole`, each a polyline: a line the hole cuts is two, one it
/// misses is itself, one inside it is none.
pub fn line_outside_convex(line: &[P2], hole: &[P2]) -> Vec<Vec<P2>> {
    let sides = convex_sides(hole);
    let mut out: Vec<Vec<P2>> = Vec::new();
    let mut now: Vec<P2> = Vec::new();
    for w in line.windows(2) {
        let (a, b) = (w[0], w[1]);
        let push = |now: &mut Vec<P2>, q: P2| {
            if now.last() != Some(&q) {
                now.push(q);
            }
        };
        let Some((t0, t1)) = stretch_inside(&sides, a, b) else {
            push(&mut now, a);
            push(&mut now, b);
            continue;
        };
        if t0 > 0.0 {
            push(&mut now, a);
            push(&mut now, a + (b - a) * t0);
        }
        if now.len() >= 2 {
            out.push(std::mem::take(&mut now));
        }
        now.clear();
        if t1 < 1.0 {
            push(&mut now, a + (b - a) * t1);
            push(&mut now, b);
        }
    }
    if now.len() >= 2 {
        out.push(now);
    }
    out
}

/// The interpolated depth at a pixel covered by a projected triangle.
pub(crate) fn depth_at([a, b, c]: [(f64, f64, f64); 3], (x, y): (f64, f64)) -> Option<f64> {
    let area = (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
    if !area.is_finite() || area.abs() <= 1e-12 {
        return None;
    }
    let wa = ((b.0 - x) * (c.1 - y) - (b.1 - y) * (c.0 - x)) / area;
    let wb = ((c.0 - x) * (a.1 - y) - (c.1 - y) * (a.0 - x)) / area;
    let wc = 1.0 - wa - wb;
    let z = wa * a.2 + wb * b.2 + wc * c.2;
    (wa >= -1e-9 && wb >= -1e-9 && wc >= -1e-9 && z.is_finite()).then_some(z)
}

/// How far along `a`→`b` the point nearest `p` lies, from 0 at `a` to 1 at `b`.
pub fn param_on_segment(p: P2, a: P2, b: P2) -> f64 {
    let d = b - a;
    let len2 = d.dot(d);
    if len2 > 0.0 { ((p - a).dot(d) / len2).clamp(0.0, 1.0) } else { 0.0 }
}

/// How near two points are the same corner to [`joined`], mm.
const SAME: f64 = 0.01;

/// `pieces` that lie side by side, not overlapping, as the outlines of what they cover together: each a list of loops, its
/// outline counter-clockwise first, then its holes clockwise, with no corner in a straight line. Sides two pieces share (one
/// piece's whole against part of another's, too) are gone. None where the sides left don't close.
pub(crate) fn joined(pieces: &[Vec<P2>]) -> Option<Vec<Vec<Vec<P2>>>> {
    // The corners, each once, and each piece's sides between them, counter-clockwise.
    let mut corners: Vec<P2> = Vec::new();
    let mut sides: Vec<(usize, usize)> = Vec::new();
    for piece in pieces.iter().filter(|p| p.len() >= 3) {
        let mut ring: Vec<usize> = piece
            .iter()
            .map(|p| {
                corners.iter().position(|q| q.dist(*p) <= SAME).unwrap_or_else(|| {
                    corners.push(*p);
                    corners.len() - 1
                })
            })
            .collect();
        if area(piece) < 0.0 {
            ring.reverse();
        }
        sides.extend(ring.iter().copied().zip(ring.iter().copied().cycle().skip(1)).filter(|(a, b)| a != b));
    }
    // Each side cut at the corners on it, and each stretch gone over both ways taken out.
    let mut left: std::collections::BTreeMap<(usize, usize), usize> = std::collections::BTreeMap::new();
    for (a, b) in sides {
        let (p, q) = (corners[a], corners[b]);
        let mut on: Vec<(f64, usize)> = (0..corners.len())
            .filter(|k| *k != a && *k != b && dist_to_segment(corners[*k], p, q) <= SAME)
            .map(|k| (param_on_segment(corners[k], p, q), k))
            .collect();
        on.sort_by(|x, y| x.0.total_cmp(&y.0));
        let stops: Vec<usize> = std::iter::once(a).chain(on.into_iter().map(|(_, k)| k)).chain([b]).collect();
        for w in stops.windows(2) {
            match left.get_mut(&(w[1], w[0])) {
                Some(n) if *n > 0 => *n -= 1,
                _ => *left.entry((w[0], w[1])).or_default() += 1,
            }
        }
    }
    left.retain(|_, n| *n > 0);
    // Round each loop, the inside on its left; where loops touch at a corner, the sharpest left turn keeps them apart.
    let mut loops: Vec<Vec<P2>> = Vec::new();
    while let Some((&(first, second), _)) = left.first_key_value() {
        let mut ring = vec![first];
        let (mut from, mut at) = (first, second);
        loop {
            let n = left.get_mut(&(from, at))?;
            *n -= 1;
            if *n == 0 {
                left.remove(&(from, at));
            }
            if at == first {
                break;
            }
            ring.push(at);
            let came = corners[at] - corners[from];
            let turn = |k: usize| {
                let go = corners[k] - corners[at];
                came.cross(go).atan2(came.dot(go))
            };
            let next = left.range((at, 0)..=(at, usize::MAX)).map(|((_, k), _)| *k).max_by(|x, y| turn(*x).total_cmp(&turn(*y)))?;
            (from, at) = (at, next);
        }
        let ring: Vec<P2> = ring.into_iter().map(|k| corners[k]).collect();
        let n = ring.len();
        let bent = |i: &usize| dist_to_segment(ring[*i], ring[(i + n - 1) % n], ring[(i + 1) % n]) > SAME;
        let ring: Vec<P2> = (0..n).filter(bent).map(|i| ring[i]).collect();
        if ring.len() >= 3 && area(&ring).abs() > 1.0 {
            loops.push(ring);
        }
    }
    let (outlines, holes): (Vec<_>, Vec<_>) = loops.into_iter().partition(|l| area(l) > 0.0);
    let mut out: Vec<Vec<Vec<P2>>> = outlines.into_iter().map(|l| vec![l]).collect();
    for hole in holes {
        // In the smallest outline round it.
        let inside = |o: &Vec<Vec<P2>>| o.first().is_some_and(|l| ring_edges(&hole).all(|(a, b)| contains(l, (a + b) * 0.5)));
        let round = |o: &Vec<Vec<P2>>| o.first().map_or(f64::INFINITY, |l| area(l));
        out.iter_mut().filter(|o| inside(o)).min_by(|a, b| round(a).total_cmp(&round(b)))?.push(hole);
    }
    Some(out)
}

pub fn dist_to_segment(p: P2, a: P2, b: P2) -> f64 {
    p.dist(a + (b - a) * param_on_segment(p, a, b))
}

/// Where the line through `a` and `b` meets the line through `c` and `d`; `None` when they're
/// parallel.
pub fn line_intersection(a: P2, b: P2, c: P2, d: P2) -> Option<P2> {
    let (r, s) = (b - a, d - c);
    let den = r.cross(s);
    if den.abs() <= 1e-12 * r.length() * s.length() {
        return None;
    }
    Some(a + r * ((c - a).cross(s) / den))
}

/// Where `a`→`b` properly crosses `c`→`d`, as a parameter along `a`→`b` strictly inside (0, 1).
pub(crate) fn crossing(a: P2, b: P2, c: P2, d: P2) -> Option<f64> {
    let (r, s) = (b - a, d - c);
    let den = r.cross(s);
    if den.abs() <= 1e-12 * r.length() * s.length() {
        return None; // parallel
    }
    let t = (c - a).cross(s) / den;
    let u = (c - a).cross(r) / den;
    (t > 0.0 && t < 1.0 && u > 0.0 && u < 1.0).then_some(t)
}

/// The segments cut wherever another one crosses them or ends on them.
fn split(segs: &[(P2, P2)], tol: f64) -> Vec<(P2, P2)> {
    let grid = SegGrid::new(segs, tol);
    split_among(segs, tol, |i| grid.near(i))
}

/// [`split`] with each segment's others those `others` gives (in any order, each once: the cuts are sorted).
fn split_among(segs: &[(P2, P2)], tol: f64, others: impl Fn(usize) -> Vec<usize>) -> Vec<(P2, P2)> {
    let mut out = Vec::new();
    for (i, &(a, b)) in segs.iter().enumerate() {
        let mut ts = vec![0.0, 1.0];
        for j in others(i) {
            let Some(&(c, d)) = segs.get(j) else { continue };
            if i == j {
                continue;
            }
            // An end of the other segment on this one: a T-junction or a collinear overlap.
            for q in [c, d] {
                if dist_to_segment(q, a, b) <= tol {
                    ts.push(param_on_segment(q, a, b));
                }
            }
            ts.extend(crossing(a, b, c, d));
        }
        ts.sort_by(f64::total_cmp);
        let pts: Vec<P2> = ts.iter().map(|&t| a + (b - a) * t).collect();
        out.extend(pts.windows(2).filter_map(|w| match w {
            [p, q] if p.dist(*q) > tol => Some((*p, *q)),
            _ => None,
        }));
    }
    out
}

/// Segments' boxes, grown by a tolerance, in a grid of cells: a segment's others that may touch it are those that share
/// a cell with it. One whose box isn't in finite numbers, or spans too many cells, is with every other.
struct SegGrid {
    cells: std::collections::HashMap<(i64, i64), Vec<usize>>,
    boxes: Vec<Option<[i64; 4]>>,
    wide: Vec<usize>,
    all: usize,
}

impl SegGrid {
    const MAX_CELLS: i64 = 1024;

    fn new(segs: &[(P2, P2)], tol: f64) -> SegGrid {
        // Cells about as big as a segment is long, on average, so each holds a few.
        let grow = tol.abs() + 1e-9;
        let finite: Vec<&(P2, P2)> = segs.iter().filter(|(a, b)| a.is_finite() && b.is_finite()).collect();
        let mean = finite.iter().map(|(a, b)| a.dist(*b)).sum::<f64>() / finite.len().max(1) as f64;
        let cell = (mean.max(grow * 4.0)).max(1e-6);
        let mut g = SegGrid { cells: Default::default(), boxes: Vec::with_capacity(segs.len()), wide: Vec::new(), all: segs.len() };
        for (k, (a, b)) in segs.iter().enumerate() {
            let c = [a.0.min(b.0) - grow, a.1.min(b.1) - grow, a.0.max(b.0) + grow, a.1.max(b.1) + grow].map(|v| (v / cell).floor());
            let ok = c.iter().all(|v| v.is_finite() && v.abs() < 1e15);
            let c = c.map(|v| v as i64);
            let b = (ok && (c[2] - c[0] + 1).saturating_mul(c[3] - c[1] + 1) <= Self::MAX_CELLS).then_some(c);
            match b {
                Some([x0, y0, x1, y1]) => {
                    for x in x0..=x1 {
                        for y in y0..=y1 {
                            g.cells.entry((x, y)).or_default().push(k);
                        }
                    }
                }
                None => g.wide.push(k),
            }
            g.boxes.push(b);
        }
        g
    }

    /// Segment `i`'s others that may touch it.
    fn near(&self, i: usize) -> Vec<usize> {
        let Some(Some([x0, y0, x1, y1])) = self.boxes.get(i) else { return (0..self.all).collect() };
        let mut out = self.wide.clone();
        for x in *x0..=*x1 {
            for y in *y0..=*y1 {
                out.extend(self.cells.get(&(x, y)).into_iter().flatten());
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }
}

/// Every face of the planar graph the segments make, with ends closer than `tol` joined: each
/// bounded face counter-clockwise (positive area), and the outline of each connected piece
/// clockwise (negative area).
pub fn faces(segs: &[(P2, P2)], tol: f64) -> Vec<Vec<P2>> {
    faces_of(split(segs, tol), tol)
}

/// `p` to the micron: what a point meant to be exact is, without float noise.
pub fn micron(p: P2) -> P2 {
    P2((p.0 * 1e3).round() / 1e3, (p.1 * 1e3).round() / 1e3)
}

/// [`faces`], the segments cut by every other: its twin, which tests hold it to.
#[cfg(test)]
pub(crate) fn faces_everywhere(segs: &[(P2, P2)], tol: f64) -> Vec<Vec<P2>> {
    faces_of(split_among(segs, tol, |_| (0..segs.len()).collect()), tol)
}

/// The faces of the graph of `split` segments, ends closer than `tol` one node: the first node within `tol` of an end, in
/// the order they were met, found among those of the grid cells round it.
fn faces_of(split: Vec<(P2, P2)>, tol: f64) -> Vec<Vec<P2>> {
    let mut nodes: Vec<P2> = Vec::new();
    let cell = if tol > 0.0 { tol } else { 0.0 };
    let key = |p: P2| ((p.0 / cell).floor() as i64, (p.1 / cell).floor() as i64);
    let mut grid: std::collections::HashMap<(i64, i64), Vec<usize>> = std::collections::HashMap::new();
    let mut node = |p: P2| {
        let found = if cell > 0.0 && p.is_finite() {
            let (x, y) = key(p);
            (x - 1..=x + 1)
                .flat_map(|x| (y - 1..=y + 1).map(move |y| (x, y)))
                .filter_map(|k| grid.get(&k))
                .flatten()
                .copied()
                .filter(|&i| nodes.get(i).is_some_and(|q| q.dist(p) <= tol))
                .min()
        } else {
            nodes.iter().position(|q| q.dist(p) <= tol)
        };
        match found {
            Some(i) => i,
            None => {
                nodes.push(p);
                if cell > 0.0 && p.is_finite() {
                    grid.entry(key(p)).or_default().push(nodes.len() - 1);
                }
                nodes.len() - 1
            }
        }
    };
    let mut edges = std::collections::BTreeSet::new();
    for (a, b) in split {
        let (i, j) = (node(a), node(b));
        if i != j {
            edges.insert((i.min(j), i.max(j)));
        }
    }
    let mut around: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
    for &(i, j) in &edges {
        around[i].push(j);
        around[j].push(i);
    }
    let angle = |from: usize, to: usize| {
        let d = nodes[to] - nodes[from];
        d.1.atan2(d.0)
    };
    for (i, list) in around.iter_mut().enumerate() {
        list.sort_by(|&a, &b| angle(i, a).total_cmp(&angle(i, b)));
    }
    // Walk each half-edge once, keeping the face on the left: at every node take the edge just
    // clockwise of the one we arrived along.
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for &(i, j) in &edges {
        for start in [(i, j), (j, i)] {
            let (mut u, mut v) = start;
            let mut face = Vec::new();
            while seen.insert((u, v)) {
                face.push(nodes[u]);
                let list = &around[v];
                let k = list.iter().position(|&w| w == u).unwrap_or(0);
                let w = list[(k + list.len() - 1) % list.len()];
                (u, v) = (v, w);
            }
            if !face.is_empty() {
                out.push(face);
            }
        }
    }
    out
}

/// A room-shaped region: an outer ring (counter-clockwise) and the islands standing inside it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Region {
    pub outer: Vec<P2>,
    pub holes: Vec<Vec<P2>>,
}

impl Region {
    pub fn area(&self) -> f64 {
        area(&self.outer) - self.holes.iter().map(|h| area(h).abs()).sum::<f64>()
    }
    pub fn perimeter(&self) -> f64 {
        perimeter(&self.outer) + self.holes.iter().map(|h| perimeter(h)).sum::<f64>()
    }
}

/// A selection box dragged from one point to another (a screen's pixels or a plan's millimetres alike): dragged
/// left to right it is a window, which takes what lies wholly inside it; right to left a crossing, which takes what lies inside
/// it or crosses its edges too. The one rule every view that boxes elements goes by (an adaptive family's modelling view, a
/// family's plans and elevations), each handing it what it draws an element with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SelectBox {
    pub lo: P2,
    pub hi: P2,
    pub crossing: bool,
}

impl SelectBox {
    /// The box dragged from `from` to `to`: a crossing when dragged leftwards, else a window.
    pub fn dragged(from: P2, to: P2) -> SelectBox {
        SelectBox { lo: P2(from.0.min(to.0), from.1.min(to.1)), hi: P2(from.0.max(to.0), from.1.max(to.1)), crossing: to.0 < from.0 }
    }

    /// Whether `p` lies in it, its edges counting.
    pub fn holds(&self, p: P2) -> bool {
        p.0 >= self.lo.0 && p.0 <= self.hi.0 && p.1 >= self.lo.1 && p.1 <= self.hi.1
    }

    /// Whether some of segment `a`-`b` lies in it: clipped to it, something is left (Liang-Barsky).
    pub fn meets(&self, a: P2, b: P2) -> bool {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let (mut lo, mut hi) = (0.0_f64, 1.0_f64);
        for (den, num) in [(-dx, a.0 - self.lo.0), (dx, self.hi.0 - a.0), (-dy, a.1 - self.lo.1), (dy, self.hi.1 - a.1)] {
            if den.abs() < 1e-12 {
                if num < 0. {
                    return false;
                }
            } else {
                let t = num / den;
                if den < 0. { lo = lo.max(t) } else { hi = hi.min(t) }
            }
        }
        lo <= hi
    }

    /// Whether it takes an element drawn as `pieces`, segments (a point is one of no length): a window when every one of them
    /// lies in it, a crossing when any lies in it or crosses its edges. What draws nothing, or anything not finite, is never
    /// taken.
    pub fn takes(&self, pieces: &[(P2, P2)]) -> bool {
        if pieces.is_empty() || pieces.iter().any(|(a, b)| !a.is_finite() || !b.is_finite()) {
            return false;
        }
        if self.crossing {
            pieces.iter().any(|(a, b)| self.holds(*a) || self.holds(*b) || self.meets(*a, *b))
        } else {
            pieces.iter().all(|(a, b)| self.holds(*a) && self.holds(*b))
        }
    }

    /// Whether some of triangle `t` lies in it, its edges counting: a corner of the triangle in it, an edge of the triangle
    /// across it, or the whole of it inside the triangle. What a crossing takes a face by, where a face selects what it is
    /// of (Select Elements by Face). A triangle not finite is never touched.
    pub fn touches(&self, t: &[P2; 3]) -> bool {
        if t.iter().any(|p| !p.is_finite()) {
            return false;
        }
        if t.iter().any(|p| self.holds(*p)) || (0..3).any(|k| self.meets(t[k], t[(k + 1) % 3])) {
            return true;
        }
        // None of its edges reaches the box: the box is wholly inside it or wholly outside, as any one of its corners is.
        let side = |a: P2, b: P2, p: P2| (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0);
        let s = [side(t[0], t[1], self.lo), side(t[1], t[2], self.lo), side(t[2], t[0], self.lo)];
        side(t[0], t[1], t[2]).abs() > 1e-12 && (s.iter().all(|x| *x >= 0.0) || s.iter().all(|x| *x <= 0.0))
    }
}

/// The region around `p`: the smallest loop of segments enclosing it, minus any separate pieces
/// standing inside it (a shaft in an open office). `None` when nothing encloses `p`.
pub fn region_at(segs: &[(P2, P2)], p: P2, tol: f64) -> Option<Region> {
    region_in(&faces(segs, tol), p, tol)
}

/// The faces [`faces`] makes, each with its area and box found once: what [`region_in`] asks of every face, for each point,
/// asked of a plan once. A tower's storey placed thousands of room labels, each looking at every face.
#[derive(Debug, Clone, Default)]
pub struct Faces {
    rings: Vec<Vec<P2>>,
    areas: Vec<f64>,
    /// `[x0, y0, x1, y1]`, grown by [`Faces::SLACK`] so a point the ring holds is surely in it.
    boxes: Vec<[f64; 4]>,
}

impl Faces {
    /// How far past a ring's corners its box reaches, mm: past any rounding of [`contains`] at a ring's edge.
    const SLACK: f64 = 1.0;

    pub fn new(rings: Vec<Vec<P2>>) -> Faces {
        let areas = rings.iter().map(|f| area(f)).collect();
        let boxes = rings.iter().map(|f| ring_box(f, Faces::SLACK)).collect();
        Faces { rings, areas, boxes }
    }

    /// [`region_in`] among these faces: the same region, found by their boxes first.
    pub fn region_in(&self, p: P2, tol: f64) -> Option<Region> {
        let holds = |b: &[f64; 4], q: P2| b[0] <= q.0 && q.0 <= b[2] && b[1] <= q.1 && q.1 <= b[3];
        let all = || self.rings.iter().zip(&self.areas).zip(&self.boxes).map(|((f, a), b)| (f, *a, b));
        let (outer, _, ob) =
            all().filter(|(f, a, b)| *a > tol * tol && holds(b, p) && contains(f, p)).min_by(|a, b| a.1.total_cmp(&b.1))?;
        // Outlines of other pieces lying inside it; ours is the one around `p`.
        let islands: Vec<&Vec<P2>> = all()
            .filter(|(f, a, b)| {
                *a < 0.0
                    && b[0] >= ob[0]
                    && b[1] >= ob[1]
                    && b[2] <= ob[2]
                    && b[3] <= ob[3]
                    && !contains(f, p)
                    && f.iter().all(|q| contains(outer, *q))
            })
            .map(|(f, _, _)| f)
            .collect();
        let holes = islands
            .iter()
            .filter(|h| !islands.iter().any(|o| !std::ptr::eq(*o, **h) && h.iter().all(|q| contains(o, *q))))
            .map(|h| h.iter().rev().copied().collect())
            .collect();
        let found = Region { outer: outer.clone(), holes };
        // Its twin, which tests hold it to: every face asked, as `region_in` asks.
        #[cfg(test)]
        assert_eq!(Some(&found), region_in(&self.rings, p, tol).as_ref(), "faces found by their boxes aren't those every face gives");
        Some(found)
    }

    /// Every region the rings close, each less the islands standing inside it: what [`Faces::region_in`] gives for a point in it.
    pub fn regions(&self, tol: f64) -> Vec<Region> {
        let round = self.rings.iter().zip(&self.areas).filter(|(_, a)| **a > tol * tol);
        round
            .filter_map(|(ring, _)| {
                let mut edges: Vec<(P2, P2)> = ring_edges(ring).collect();
                edges.sort_by(|a, b| b.0.dist(b.1).total_cmp(&a.0.dist(a.1)));
                // Just inside one of its edges: past the longest ones it is too thin to be a region.
                edges.iter().take(8).find_map(|(a, b)| {
                    let p = (*a + *b) * 0.5 + (*b - *a).unit().perp() * (tol / 2.0);
                    self.region_in(p, tol).filter(|g| g.outer == *ring)
                })
            })
            .collect()
    }
}

/// A point well inside `g`, clear of its holes: the middle of its widest stretch, half way up one of its tallest bands. None for
/// a region with no width.
pub fn inner_point(g: &Region) -> Option<P2> {
    let edges: Vec<(P2, P2)> = std::iter::once(&g.outer).chain(&g.holes).flat_map(|r| ring_edges(r)).collect();
    let mut ys: Vec<f64> = edges.iter().map(|(a, _)| a.1).collect();
    ys.sort_by(f64::total_cmp);
    let mut bands: Vec<(f64, f64)> = ys.windows(2).filter_map(|w| Some((w.last()? - w.first()?, (w.first()? + w.last()?) / 2.0))).collect();
    bands.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut best: Option<(f64, P2)> = None;
    for (tall, y) in bands.into_iter().take(16).filter(|(tall, _)| *tall > 0.0) {
        let mut xs: Vec<f64> =
            edges.iter().filter(|(a, b)| (a.1 > y) != (b.1 > y)).map(|(a, b)| a.0 + (y - a.1) * (b.0 - a.0) / (b.1 - a.1)).collect();
        xs.sort_by(f64::total_cmp);
        for [from, to] in xs.as_chunks::<2>().0 {
            let room = (to - from).min(tall);
            if room > 0.0 && best.is_none_or(|(b, _)| room > b) {
                best = Some((room, P2((from + to) / 2.0, y)));
            }
        }
    }
    best.map(|(_, p)| p)
}

/// A ring's box, `[x0, y0, x1, y1]`, grown by `grow`; an empty ring's holds nothing, one not finite everything.
pub fn ring_box(ring: &[P2], grow: f64) -> [f64; 4] {
    let b = ring.iter().fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |b, p| {
        [b[0].min(p.0), b[1].min(p.1), b[2].max(p.0), b[3].max(p.1)]
    });
    if ring.iter().any(|p| !p.0.is_finite() || !p.1.is_finite()) {
        return [f64::NEG_INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::INFINITY];
    }
    [b[0] - grow, b[1] - grow, b[2] + grow, b[3] + grow]
}

/// What [`region_at`] answers, among faces already made by [`faces`]: the arrangement of a plan's walls is the costly part,
/// and a caller that asks about many points of one plan (the Revit import tries a grid of them per room) makes it once.
pub fn region_in(all: &[Vec<P2>], p: P2, tol: f64) -> Option<Region> {
    let outer = all.iter().filter(|f| area(f) > tol * tol && contains(f, p)).min_by(|a, b| area(a).total_cmp(&area(b)))?;
    // Outlines of other pieces lying inside it; ours is the one around `p`.
    let islands: Vec<&Vec<P2>> = all.iter().filter(|f| area(f) < 0.0 && !contains(f, p) && f.iter().all(|q| contains(outer, *q))).collect();
    let holes = islands
        .iter()
        .filter(|h| !islands.iter().any(|o| !std::ptr::eq(*o, **h) && h.iter().all(|q| contains(o, *q))))
        .map(|h| h.iter().rev().copied().collect())
        .collect();
    Some(Region { outer: outer.clone(), holes })
}

/// The most pieces [`split_holes`] makes of one footprint.
pub const MAX_PIECES: usize = 64;

/// One of the pieces a footprint with courtyards is cut into: a convex ring, counter-clockwise, and its edges (numbered from its first
/// point, edge `i` running to point `i + 1`) that the cut made, which lie along no edge of the footprint.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub ring: Vec<P2>,
    pub cut: Vec<usize>,
}

/// A footprint with courtyards cut into convex pieces that leave the courtyards open, or none where it cannot be: a ring that is not
/// simple, a courtyard that is not inside it or crosses another, more pieces than [`MAX_PIECES`], or anything not finite. The footprint is
/// cut along the vertical through each of its corners, which leaves trapezoids, and trapezoids that make a convex piece together are
/// joined. The pieces fill exactly the area of the footprint less its courtyards, which is checked.
pub fn split_holes(outer: &[P2], holes: &[Vec<P2>]) -> Option<Vec<Piece>> {
    const EPS: f64 = 1e-6;
    // Corners closer across than this are on one vertical (a footprint turned a hair off the grid has corners a thousandth of a
    // millimetre apart, and a strip that thin is no piece); a strip loses at most this much of the area, which the check allows.
    const STRIP: f64 = 0.5;
    let rings: Vec<&[P2]> = std::iter::once(outer).chain(holes.iter().map(Vec::as_slice)).collect();
    if rings.iter().any(|r| r.len() < 3 || r.iter().any(|p| !p.is_finite() || p.0.abs() > 1e9 || p.1.abs() > 1e9)) {
        return None;
    }
    let edges: Vec<(P2, P2)> = rings.iter().flat_map(|r| ring_edges(r)).collect();
    let want = area(outer).abs() - holes.iter().map(|h| area(h).abs()).sum::<f64>();
    if want.is_nan() || want <= 0.0 {
        return None;
    }
    let mut xs: Vec<f64> = edges.iter().flat_map(|(a, b)| [a.0, b.0]).collect();
    xs.sort_by(f64::total_cmp);
    xs.dedup_by(|a, b| (*a - *b).abs() < STRIP);
    // Between two verticals, the edges that cross the strip whole, in order from the bottom: they pair up (inside, outside, ...).
    let y_at = |(a, b): (P2, P2), x: f64| a.1 + (b.1 - a.1) * (x - a.0) / (b.0 - a.0);
    let mut pieces: Vec<Vec<P2>> = Vec::new();
    for w in xs.windows(2) {
        let (x0, x1) = (w[0], w[1]);
        let xm = (x0 + x1) / 2.0;
        let mut across: Vec<(P2, P2)> = edges
            .iter()
            .copied()
            .filter(|(a, b)| (b.0 - a.0).abs() > STRIP && a.0.min(b.0) <= x0 + STRIP && a.0.max(b.0) >= x1 - STRIP)
            .collect();
        across.sort_by(|a, b| y_at(*a, xm).total_cmp(&y_at(*b, xm)));
        if across.len() % 2 == 1 {
            return None;
        }
        for pair in across.as_chunks::<2>().0 {
            let (lo, hi) = (pair[0], pair[1]);
            let mut ring = vec![P2(x0, y_at(lo, x0)), P2(x1, y_at(lo, x1)), P2(x1, y_at(hi, x1)), P2(x0, y_at(hi, x0))];
            ring.dedup_by(|a, b| a.dist(*b) < EPS);
            if ring.len() > 1 && ring[0].dist(ring[ring.len() - 1]) < EPS {
                ring.pop();
            }
            if ring.len() >= 3 && area(&ring) > 100.0 {
                pieces.push(ring);
            }
            if pieces.len() > 20 * MAX_PIECES {
                return None;
            }
        }
    }
    // Joined where two share a whole edge and the result is still convex.
    let convex = |r: &[P2]| {
        let n = r.len();
        (0..n).all(|i| (r[(i + 1) % n] - r[i]).cross(r[(i + 2) % n] - r[(i + 1) % n]) >= -EPS)
    };
    // `a` and `b` joined along the edge they share, if they share a whole one and the result is convex.
    let join = |a: &[P2], b: &[P2]| -> Option<Vec<P2>> {
        for (ai, (_, q)) in ring_edges(a).enumerate() {
            let p = a[ai];
            let Some(bi) = ring_edges(b).position(|(u, v)| u.dist(q) < EPS && v.dist(p) < EPS) else { continue };
            // a runs p -> q along the shared edge, b runs q -> p: round a from q back to p, then round b from p on to q.
            let (na, nb) = (a.len(), b.len());
            let mut ring: Vec<P2> = (0..na).map(|k| a[(ai + 1 + k) % na]).collect();
            ring.extend((2..nb).map(|k| b[(bi + k) % nb]));
            ring.dedup_by(|x, y| x.dist(*y) < EPS);
            let n = ring.len();
            let kept: Vec<P2> = (0..n)
                .filter(|k| (ring[*k] - ring[(k + n - 1) % n]).cross(ring[(k + 1) % n] - ring[*k]).abs() > EPS * 1e-3)
                .map(|k| ring[k])
                .collect();
            if kept.len() >= 3 && convex(&kept) && (area(&kept) - area(a) - area(b)).abs() <= 1e-6 * area(&kept).abs().max(1.0) {
                return Some(kept);
            }
        }
        None
    };
    loop {
        let mut found = None;
        'search: for i in 0..pieces.len() {
            for j in i + 1..pieces.len() {
                if let Some(joined) = join(&pieces[i], &pieces[j]) {
                    found = Some((i, j, joined));
                    break 'search;
                }
            }
        }
        let Some((i, j, joined)) = found else { break };
        pieces[i] = joined;
        pieces.remove(j);
    }
    if pieces.is_empty() || pieces.len() > MAX_PIECES {
        return None;
    }
    let got: f64 = pieces.iter().map(|r| area(r)).sum();
    if (got - want).abs() > 1e-3 * want.max(1.0) {
        return None;
    }
    // The edges of a piece that lie along no edge of the footprint were made by the cut.
    let on_edge = |a: P2, b: P2| edges.iter().any(|(u, v)| dist_to_segment(a, *u, *v) < 1e-3 && dist_to_segment(b, *u, *v) < 1e-3);
    Some(
        pieces
            .into_iter()
            .map(|ring| {
                let cut = ring_edges(&ring).enumerate().filter(|(_, (a, b))| !on_edge(*a, *b)).map(|(i, _)| i).collect();
                Piece { ring, cut }
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The faces of segments cut through a grid of their boxes are those of segments each cut by every other: random lines
    /// on a 1 m lattice and off it, crossing, meeting end to end, ending on one another, overlapping and just missing.
    /// A layer's ring at a wall's corner, with an edge out and back along one side; two parts an edge joins; and one with none.
    #[test]
    fn a_ring_loses_the_edges_that_run_out_and_back() {
        let ring = |r: &[(f64, f64)]| r.iter().map(|(x, y)| P2(*x, *y)).collect::<Vec<_>>();
        let areas = |r: &[(f64, f64)]| {
            without_fins(&ring(r)).map(|all| {
                let mut a: Vec<(f64, usize)> = all.iter().map(|r| (area(r).round(), r.len())).collect();
                a.sort_by(|x, y| x.0.total_cmp(&y.0));
                a
            })
        };
        let layer = [(7100.0, 1100.0), (7100.0, 1100.0), (6900.0, 1100.0), (6885.0, 1115.0), (5115.0, 1115.0), (5100.0, 1100.0)];
        assert_eq!(areas(&layer), Some(vec![(26775.0, 4)]));
        let two = [
            (0.0, 0.0),
            (1.0, 0.0),
            (1.0, 0.5),
            (3.0, 0.5),
            (3.0, 0.0),
            (5.0, 0.0),
            (5.0, 1.0),
            (3.0, 1.0),
            (3.0, 0.5),
            (1.0, 0.5),
            (1.0, 1.0),
            (0.0, 1.0),
        ];
        assert_eq!(areas(&two), Some(vec![(1.0, 4), (2.0, 4)]));
        assert_eq!(areas(&[(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (2.0, 1.0), (0.0, 4.0)]), None);
        assert_eq!(areas(&[(0.0, 0.0), (4.0, 0.0), (0.0, 0.0)]), Some(Vec::new()));
        assert_eq!(without_fins(&[]), None);
    }

    #[test]
    fn faces_found_through_a_grid_are_those_found_among_every_segment() {
        let mut seed = 0x9e37_79b9_u64;
        let mut next = |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % n
        };
        for round in 0..40 {
            let mut segs = Vec::new();
            for _ in 0..(20 + round * 5) {
                let p = P2(next(20) as f64 * 1000.0, next(20) as f64 * 1000.0);
                let q = if next(3) == 0 {
                    p + P2(next(9000) as f64 - 4500.0, next(9000) as f64 - 4500.0)
                } else {
                    p + if next(2) == 0 { P2(next(8) as f64 * 1000.0, 0.0) } else { P2(0.0, next(8) as f64 * 1000.0) }
                };
                segs.push((p, q));
                // Now and then one a hair off another's end.
                if next(10) == 0 {
                    segs.push((q + P2(0.0005, 0.0), q + P2(1500.0, 700.0)));
                }
            }
            assert_eq!(faces(&segs, 1e-3), faces_everywhere(&segs, 1e-3), "round {round}");
        }
    }

    #[test]
    fn a_line_under_convex_rings_is_kept_where_they_cover_it_as_one() {
        let square = |x: f64| [P2(x, 0.0), P2(x + 4.0, 0.0), P2(x + 4.0, 4.0), P2(x, 4.0)];
        let (a, b, away) = (square(0.0), square(4.0), square(20.0));
        let covers: [&[P2]; 3] = [&b, &away, &a];
        // Through two that meet: one run from the first's side to the second's, whichever way round a ring turns.
        let through = vec![vec![P2(0.0, 2.0), P2(8.0, 2.0)]];
        assert_eq!(line_under_convex(&[P2(-3.0, 2.0), P2(12.0, 2.0)], &covers, 0.0), through);
        let turned: Vec<P2> = a.iter().rev().copied().collect();
        assert_eq!(line_under_convex(&[P2(-3.0, 2.0), P2(12.0, 2.0)], &[&b, &turned], 0.0), through);
        // Along the joint of the two it is under them; along their outer edge it is not, nor clear of them.
        assert_eq!(line_under_convex(&[P2(4.0, 1.0), P2(4.0, 3.0)], &covers, 0.1), vec![vec![P2(4.0, 1.0), P2(4.0, 3.0)]]);
        assert!(line_under_convex(&[P2(1.0, 0.0), P2(3.0, 0.0)], &covers, 0.1).is_empty());
        assert!(line_under_convex(&[P2(1.0, 9.0), P2(3.0, 9.0)], &covers, 0.1).is_empty());
        // A line that turns under them stays one line; one of no length, or none, is none.
        let bent = [P2(1.0, 1.0), P2(3.0, 1.0), P2(3.0, 3.0)];
        assert_eq!(line_under_convex(&bent, &covers, 0.1), vec![bent.to_vec()]);
        assert!(line_under_convex(&[P2(1.0, 1.0), P2(1.0, 1.0)], &covers, 0.1).is_empty());
        assert!(line_under_convex(&[], &covers, 0.1).is_empty() && line_under_convex(&bent, &[], 0.1).is_empty());
        assert!(line_under_convex(&[P2(f64::NAN, 1.0), P2(3.0, 1.0)], &covers, 0.1).is_empty());
    }

    #[test]
    fn rings_grow_outward_at_every_edge() {
        let l = [P2(0.0, 0.0), P2(4000.0, 0.0), P2(4000.0, 2000.0), P2(2000.0, 2000.0), P2(2000.0, 5000.0), P2(0.0, 5000.0)];
        let g = grow(&l, 100.0);
        assert_eq!(g[0], P2(-100.0, -100.0));
        assert_eq!(g[3], P2(2100.0, 2100.0), "an inner corner moves out too");
        // d times the perimeter, and d² for each outer corner less each inner one: five less one.
        assert!((area(&g) - area(&l) - 100.0 * perimeter(&l) - 4.0 * 100.0 * 100.0).abs() < 1e-6);
    }

    #[test]
    fn rings_clip_to_where_a_linear_function_is_not_negative() {
        let sq = [P2(0.0, 0.0), P2(4.0, 0.0), P2(4.0, 4.0), P2(0.0, 4.0)];
        let left = clip(&sq, |p| 1.0 - p.0);
        assert_eq!(area(&left), 4.0);
        assert!(clip(&sq, |p| -1.0 - p.0).is_empty());
        assert_eq!(clip(&sq, |p| 9.0 - p.0), sq);
    }

    #[test]
    fn subtracting_an_empty_hole_leaves_the_ring_whole() {
        let ring = vec![P2(0., 0.), P2(4., 0.), P2(4., 4.), P2(0., 4.)];
        assert_eq!(subtract_convex(&ring, &[]), vec![ring]);
    }

    #[test]
    fn a_convex_hole_is_cut_out_of_a_ring_in_pieces_that_never_overlap_it() {
        let square = |lo: f64, hi: f64| vec![P2(lo, lo), P2(hi, lo), P2(hi, hi), P2(lo, hi)];
        let (ring, hole) = (square(0.0, 4.0), square(1.0, 3.0));
        let pieces = subtract_convex(&ring, &hole);
        assert!((pieces.iter().map(|p| area(p)).sum::<f64>() - 12.0).abs() < 1e-9, "16 less the hole's 4");
        // Nothing of any piece lies inside the hole, and the rest of the ring is covered.
        for (x, y) in [(2.0, 2.0), (1.5, 2.5), (2.9, 1.1)] {
            assert!(!pieces.iter().any(|p| contains(p, P2(x, y))), "({x}, {y}) is in the hole");
        }
        for (x, y) in [(0.5, 0.5), (3.5, 3.5), (2.0, 0.5), (0.5, 2.0), (3.5, 2.0), (2.0, 3.5)] {
            assert!(pieces.iter().any(|p| contains(p, P2(x, y))), "({x}, {y}) is lost");
        }
        // A hole turned the other way round cuts the same; one that is not there, or covers the ring, is nothing or everything.
        let turned: Vec<P2> = hole.iter().rev().copied().collect();
        assert!((subtract_convex(&ring, &turned).iter().map(|p| area(p)).sum::<f64>() - 12.0).abs() < 1e-9);
        assert_eq!(subtract_convex(&ring, &square(10.0, 12.0)), vec![ring.clone()]);
        assert!(subtract_convex(&ring, &square(-1.0, 5.0)).is_empty());
        // Half over the edge: what is left is the other half.
        let edge = vec![P2(2.0, -1.0), P2(6.0, -1.0), P2(6.0, 5.0), P2(2.0, 5.0)];
        assert!((subtract_convex(&ring, &edge).iter().map(|p| area(p)).sum::<f64>() - 8.0).abs() < 1e-9);
    }

    #[test]
    fn drawing_queries_treat_an_edge_and_a_strict_crossing_differently() {
        let tri = [(0., 0., 10.), (4., 0., 14.), (0., 4., 18.)];
        assert_eq!(depth_at(tri, (1., 1.)), Some(13.));
        assert_eq!(depth_at(tri, (2., 2.)), Some(16.));
        assert_eq!(depth_at([tri[2], tri[1], tri[0]], (2., 2.)), Some(16.));
        assert_eq!(depth_at(tri, (3., 3.)), None);
        assert_eq!(depth_at([tri[0]; 3], (0., 0.)), None);
        let across = |x| crossing(P2(0., 0.), P2(4., 0.), P2(x, -1.), P2(x, 1.));
        assert_eq!(across(1.), Some(0.25));
        assert_eq!(across(0.), None);
        assert_eq!(across(4.), None);
        // A T junction touches the interior of the first segment at an end of the second.
        assert_eq!(crossing(P2(0., 0.), P2(4., 0.), P2(1., 0.), P2(1., 1.)), None);
        assert_eq!(crossing(P2(0., 0.), P2(4., 0.), P2(1., 0.), P2(3., 0.)), None);
    }

    #[test]
    fn a_line_through_a_convex_hole_keeps_the_parts_outside_it() {
        let hole = [P2(1.0, 1.0), P2(3.0, 1.0), P2(3.0, 3.0), P2(1.0, 3.0)];
        let line = [P2(-2.0, 2.0), P2(6.0, 2.0)];
        assert_eq!(line_outside_convex(&line, &hole), vec![vec![P2(-2.0, 2.0), P2(1.0, 2.0)], vec![P2(3.0, 2.0), P2(6.0, 2.0)]]);
        // A line that misses it stays whole; one inside it is gone; a bend outside stays one line.
        assert_eq!(line_outside_convex(&[P2(-2.0, 5.0), P2(6.0, 5.0)], &hole), vec![vec![P2(-2.0, 5.0), P2(6.0, 5.0)]]);
        assert!(line_outside_convex(&[P2(1.5, 2.0), P2(2.5, 2.0)], &hole).is_empty());
        let bent = [P2(0.0, 0.0), P2(0.0, 5.0), P2(5.0, 5.0)];
        assert_eq!(line_outside_convex(&bent, &hole), vec![bent.to_vec()]);
        // One that ends inside the hole stops at its edge.
        assert_eq!(line_outside_convex(&[P2(-2.0, 2.0), P2(2.0, 2.0)], &hole), vec![vec![P2(-2.0, 2.0), P2(1.0, 2.0)]]);
    }

    #[test]
    fn concave_outlines_triangulate_into_their_area() {
        // An L, counter-clockwise; its inner corner can't be an ear.
        let l = [P2(0.0, 0.0), P2(4000.0, 0.0), P2(4000.0, 2000.0), P2(2000.0, 2000.0), P2(2000.0, 5000.0), P2(0.0, 5000.0)];
        let tris = triangulate(&l);
        assert_eq!(tris.len(), 4);
        let areas: Vec<f64> = tris.iter().map(|t| area(&t.map(|i| l[i]))).collect();
        assert!(areas.iter().all(|a| *a > 0.0), "{areas:?}");
        assert!((areas.iter().sum::<f64>() - area(&l)).abs() < 1e-6);
        assert!(triangulate(&l[..2]).is_empty(), "two points enclose nothing");
        // A corner given twice, as a clipped outline may, is one corner.
        let twice = [l[0], l[1], l[2], l[2], l[3], l[4], l[5], l[0]];
        let sum: f64 = triangulate(&twice).iter().map(|t| area(&t.map(|i| twice[i]))).sum();
        assert!((sum - area(&l)).abs() < 1e-6, "{sum}");
        // A ring less a hole — a column standing in a room — is one ring
        // bridged to the hole, bridge corners given twice: it triangulates
        // into the ring's area less the hole's, not into nothing.
        let bridged = [
            P2(0.0, 0.0),
            P2(10000.0, 0.0),
            P2(10000.0, 7000.0),
            P2(0.0, 7000.0),
            P2(0.0, 0.0),
            P2(3000.0, 3000.0),
            P2(3000.0, 5000.0),
            P2(6000.0, 5000.0),
            P2(6000.0, 3000.0),
            P2(3000.0, 3000.0),
        ];
        let sum: f64 = triangulate(&bridged).iter().map(|t| area(&t.map(|i| bridged[i]))).sum();
        assert!((sum - (10000.0 * 7000.0 - 3000.0 * 2000.0)).abs() < 1e-6, "{sum}");
        // Corners lying on the boundary's own lines — a separator ending on
        // a column face along the room's edge — bound nothing and block no ear.
        let collinear = [
            P2(885.0, -3155.0),
            P2(4575.0, -3155.0),
            P2(4575.0, 5125.0),
            P2(3955.0, 5125.0),
            P2(3955.0, 5155.0),
            P2(3805.0, 5155.0),
            P2(3805.0, 5125.0),
            P2(885.0, 5125.0),
            P2(885.0, 2065.0),
            P2(855.0, 2065.0),
            P2(855.0, 1815.0),
            P2(885.0, 1815.0),
        ];
        let sum: f64 = triangulate(&collinear).iter().map(|t| area(&t.map(|i| collinear[i]))).sum();
        assert!((sum - area(&collinear)).abs() < 1e-6, "{sum} against {}", area(&collinear));
    }

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<(P2, P2)> {
        let (a, b, c, d) = (P2(x0, y0), P2(x1, y0), P2(x1, y1), P2(x0, y1));
        vec![(a, b), (b, c), (c, d), (d, a)]
    }

    fn areas(segs: &[(P2, P2)]) -> Vec<f64> {
        let mut a: Vec<f64> = faces(segs, 1.0).iter().map(|f| area(f)).collect();
        a.sort_by(f64::total_cmp);
        a
    }

    #[test]
    fn distant_takeoff_preserves_ring_area_winding_and_centroid() {
        let origin = P2(800_000_000.0, 800_000_000.0);
        let mut ring = [P2(0.0, 0.0), P2(6.0, 0.0), P2(6.0, 3.0), P2(0.0, 1.0)].map(|p| p + origin);
        let centre = origin + P2(3.5, 13.0 / 12.0);
        assert_eq!(area(&ring), 12.0);
        assert_eq!(centroid(&ring), centre);
        ring.reverse();
        assert_eq!(area(&ring), -12.0);
        assert_eq!(centroid(&ring), centre);
        assert_eq!(area(&ring[..2]), 0.0);
        assert_eq!(area(&[]), 0.0);
        let a = 80_000_000.0;
        assert_eq!(area(&[P2(a, a), P2(a + 2.5, a), P2(a, a + 3.0)]), 3.75);
    }

    #[test]
    fn ring_area_is_positive_counter_clockwise() {
        let ccw = [P2(0.0, 0.0), P2(4.0, 0.0), P2(4.0, 3.0), P2(0.0, 3.0)];
        assert_eq!(area(&ccw), 12.0);
        let cw: Vec<P2> = ccw.iter().rev().copied().collect();
        assert_eq!(area(&cw), -12.0);
        assert_eq!(perimeter(&ccw), 14.0);
    }

    #[test]
    fn contains_is_even_odd() {
        let sq = [P2(0.0, 0.0), P2(4.0, 0.0), P2(4.0, 4.0), P2(0.0, 4.0)];
        assert!(contains(&sq, P2(2.0, 2.0)));
        assert!(!contains(&sq, P2(5.0, 2.0)));
        assert!(!contains(&sq, P2(-1.0, 2.0)));
    }

    #[test]
    fn distance_to_a_segment_clamps_to_its_ends() {
        let (a, b) = (P2(0.0, 0.0), P2(10.0, 0.0));
        assert_eq!(dist_to_segment(P2(5.0, 3.0), a, b), 3.0);
        assert_eq!(dist_to_segment(P2(13.0, 4.0), a, b), 5.0);
    }

    #[test]
    fn lines_meet_where_they_cross_and_parallel_ones_never() {
        let hit = line_intersection(P2(0.0, 3000.0), P2(8000.0, 3000.0), P2(9000.0, 0.0), P2(9000.0, 6000.0));
        assert_eq!(hit, Some(P2(9000.0, 3000.0)), "past the ends of both");
        assert_eq!(line_intersection(P2(0.0, 0.0), P2(1.0, 0.0), P2(0.0, 1.0), P2(5.0, 1.0)), None);
    }

    #[test]
    fn a_closed_loop_has_an_inside_and_an_outside_face() {
        assert_eq!(areas(&rect(0.0, 0.0, 4000.0, 3000.0)), vec![-12e6, 12e6]);
    }

    #[test]
    fn partitions_split_rooms_at_t_junctions_and_crossings() {
        // A partition meeting the top and bottom walls mid-span (T-junctions)...
        let mut segs = rect(0.0, 0.0, 6000.0, 4000.0);
        segs.push((P2(2000.0, 0.0), P2(2000.0, 4000.0)));
        assert_eq!(areas(&segs), vec![-24e6, 8e6, 16e6]);
        // ...and one crossing it (an X-junction) that overshoots the outer walls.
        segs.push((P2(-500.0, 2000.0), P2(6500.0, 2000.0)));
        let rooms: Vec<f64> = areas(&segs).into_iter().filter(|a| *a > 0.0).collect();
        assert_eq!(rooms, vec![4e6, 4e6, 8e6, 8e6]);
    }

    #[test]
    fn a_wall_stub_inside_a_room_leaves_its_area_alone() {
        let mut segs = rect(0.0, 0.0, 4000.0, 3000.0);
        segs.push((P2(4000.0, 1500.0), P2(3000.0, 1500.0)));
        let r = region_at(&segs, P2(1000.0, 1000.0), 1.0).unwrap();
        assert_eq!(r.area(), 12e6);
    }

    #[test]
    fn rooms_take_the_smallest_loop_around_them_minus_free_standing_islands() {
        let mut segs = rect(0.0, 0.0, 10000.0, 10000.0);
        segs.extend(rect(4000.0, 4000.0, 6000.0, 6000.0)); // a shaft touching nothing
        segs.extend(rect(4500.0, 4500.0, 5500.0, 5500.0)); // a duct inside the shaft
        let hall = region_at(&segs, P2(1000.0, 1000.0), 1.0).unwrap();
        assert_eq!(hall.holes.len(), 1, "only the outermost island is a hole");
        assert_eq!(hall.area(), 96e6);
        assert_eq!(hall.perimeter(), 48000.0);
        let shaft = region_at(&segs, P2(4200.0, 4200.0), 1.0).unwrap();
        assert_eq!(shaft.area(), 3e6);
        assert!(region_at(&segs, P2(-10.0, 5.0), 1.0).is_none());
    }

    #[test]
    fn one_arrangement_answers_as_many_points_as_a_fresh_one_would() {
        let mut segs = rect(0.0, 0.0, 10000.0, 10000.0);
        segs.extend(rect(4000.0, 4000.0, 6000.0, 6000.0));
        segs.push((P2(0.0, 5000.0), P2(3000.0, 5000.0)));
        let all = faces(&segs, 1.0);
        for p in [P2(1000.0, 1000.0), P2(7000.0, 2000.0), P2(4200.0, 4200.0), P2(-10.0, 5.0)] {
            assert_eq!(region_in(&all, p, 1.0), region_at(&segs, p, 1.0), "at {p:?}");
        }
    }

    /// A selection box: dragged left to right a window, which takes what lies wholly inside it; right to left a
    /// crossing, which takes what it touches too. Its edges count as inside; what draws nothing, or isn't finite, is never
    /// taken.
    #[test]
    fn a_box_dragged_rightwards_takes_what_lies_wholly_inside_it_and_leftwards_what_it_touches_too() {
        let (a, b) = (P2(0.0, 0.0), P2(100.0, 50.0));
        let window = SelectBox::dragged(a, b);
        let crossing = SelectBox::dragged(b, a);
        assert!(!window.crossing && crossing.crossing);
        assert_eq!((window.lo, window.hi), (crossing.lo, crossing.hi), "the same box either way");
        // Upwards or downwards makes no difference: only left or right does.
        assert!(!SelectBox::dragged(P2(0.0, 50.0), P2(100.0, 0.0)).crossing);
        assert!(SelectBox::dragged(P2(100.0, 0.0), P2(0.0, 50.0)).crossing);
        let inside = [(P2(10.0, 10.0), P2(90.0, 40.0))];
        let half_out = [(P2(50.0, 25.0), P2(150.0, 25.0))];
        let through = [(P2(-50.0, 25.0), P2(150.0, 25.0))];
        let outside = [(P2(-50.0, 80.0), P2(150.0, 80.0))];
        let point = [(P2(30.0, 30.0), P2(30.0, 30.0))];
        let on_edge = [(P2(0.0, 0.0), P2(100.0, 50.0))];
        let ring = [(P2(10.0, 10.0), P2(90.0, 10.0)), (P2(90.0, 10.0), P2(90.0, 60.0))];
        for (what, pieces, by_window, by_crossing) in [
            ("inside", &inside[..], true, true),
            ("half out", &half_out[..], false, true),
            ("through it, both ends out", &through[..], false, true),
            ("outside", &outside[..], false, false),
            ("a point inside", &point[..], true, true),
            ("on its edges", &on_edge[..], true, true),
            ("a ring with one side out", &ring[..], false, true),
            ("nothing", &[][..], false, false),
        ] {
            assert_eq!((window.takes(pieces), crossing.takes(pieces)), (by_window, by_crossing), "{what}");
        }
        let lost = [(P2(f64::NAN, 10.0), P2(20.0, 20.0))];
        assert!(!window.takes(&lost) && !crossing.takes(&lost), "what isn't finite is never taken");
    }

    /// A face is touched by a box that lies inside it, that it lies inside, or that crosses its edge: Select Elements by
    /// Face's crossing box.
    #[test]
    fn a_box_touches_a_triangle_it_lies_in_holds_or_crosses_and_none_it_misses() {
        let boxed = SelectBox::dragged(P2(100.0, 50.0), P2(0.0, 0.0));
        for (what, t, touched) in [
            ("round the box, none of its edges near", [P2(-500.0, -500.0), P2(900.0, -500.0), P2(-500.0, 900.0)], true),
            ("the same, wound the other way", [P2(-500.0, -500.0), P2(-500.0, 900.0), P2(900.0, -500.0)], true),
            ("inside the box", [P2(10.0, 10.0), P2(40.0, 10.0), P2(10.0, 40.0)], true),
            ("a corner in the box", [P2(90.0, 40.0), P2(300.0, 40.0), P2(300.0, 200.0)], true),
            ("an edge across it, no corner in it", [P2(-50.0, 25.0), P2(150.0, 25.0), P2(50.0, 400.0)], true),
            ("meeting it at a corner", [P2(100.0, 50.0), P2(200.0, 50.0), P2(100.0, 150.0)], true),
            ("beside it", [P2(101.0, 0.0), P2(200.0, 0.0), P2(101.0, 50.0)], false),
            ("its sloping edge past the box's corner", [P2(110.0, 60.0), P2(200.0, 60.0), P2(200.0, -100.0)], false),
            ("of no area, its line through the box's corner", [P2(-300.0, -150.0), P2(-200.0, -100.0), P2(-100.0, -50.0)], false),
        ] {
            assert_eq!(boxed.touches(&t), touched, "{what}");
        }
        assert!(!boxed.touches(&[P2(f64::NAN, 0.0), P2(10.0, 10.0), P2(20.0, 0.0)]), "what isn't finite is never touched");
    }

    #[test]
    fn wall_ends_within_tolerance_still_close_a_room() {
        let segs = vec![
            (P2(0.0, 0.0), P2(4000.0, 0.0)),
            (P2(4000.4, 0.3), P2(4000.0, 3000.0)),
            (P2(4000.0, 3000.0), P2(0.0, 3000.0)),
            (P2(0.0, 3000.0), P2(0.2, -0.2)),
        ];
        let r = region_at(&segs, P2(2000.0, 1500.0), 1.0).unwrap();
        assert!((r.area() - 12e6).abs() < 3000.0, "{}", r.area());
    }

    fn sq(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<P2> {
        vec![P2(x0, y0), P2(x1, y0), P2(x1, y1), P2(x0, y1)]
    }

    fn circle(cx: f64, cy: f64, r: f64, n: usize) -> Vec<P2> {
        (0..n)
            .map(|i| {
                P2(
                    cx + r * (i as f64 / n as f64 * std::f64::consts::TAU).cos(),
                    cy + r * (i as f64 / n as f64 * std::f64::consts::TAU).sin(),
                )
            })
            .collect()
    }

    /// Checks what every cut must give: convex counter-clockwise pieces whose area is the footprint's less its courtyards, none holding a
    /// point of a courtyard.
    fn assert_cut(outer: &[P2], holes: &[Vec<P2>], pieces: &[Piece]) {
        let want = area(outer).abs() - holes.iter().map(|h| area(h).abs()).sum::<f64>();
        let got: f64 = pieces.iter().map(|p| area(&p.ring)).sum();
        assert!((got - want).abs() < 1e-6 * want, "{got} {want}");
        for p in pieces {
            assert!(area(&p.ring) > 0.0, "counter-clockwise");
            let n = p.ring.len();
            assert!((0..n).all(|i| (p.ring[(i + 1) % n] - p.ring[i]).cross(p.ring[(i + 2) % n] - p.ring[(i + 1) % n]) >= -1e-6), "convex");
            for h in holes {
                let c = h.iter().fold(P2(0.0, 0.0), |a, q| a + *q * (1.0 / h.len() as f64));
                assert!(!contains(&p.ring, c), "the courtyard's middle is inside a piece");
            }
        }
    }

    #[test]
    fn a_ring_with_an_opening_is_cut_into_convex_pieces_that_leave_it_open() {
        let (outer, hole) = (sq(0.0, 0.0, 7400.0, 7400.0), sq(2200.0, 2200.0, 5200.0, 5200.0));
        let pieces = split_holes(&outer, std::slice::from_ref(&hole)).unwrap();
        assert_cut(&outer, std::slice::from_ref(&hole), &pieces);
        assert!((4..=8).contains(&pieces.len()), "{}", pieces.len());
        // The edges along the footprint's own sides are not cut; the others are.
        assert!(pieces.iter().all(|p| p.cut.len() < p.ring.len()));
        assert!(pieces.iter().any(|p| !p.cut.is_empty()));
        let total_cut: f64 = pieces.iter().flat_map(|p| p.cut.iter().map(|i| p.ring[*i].dist(p.ring[(i + 1) % p.ring.len()]))).sum();
        assert!(total_cut > 0.0);
    }

    #[test]
    fn round_rings_two_openings_and_a_hole_by_a_corner_are_cut_without_losing_area() {
        let outer = circle(0.0, 0.0, 3700.0, 22);
        let hole = circle(0.0, 0.0, 1500.0, 16);
        let pieces = split_holes(&outer, std::slice::from_ref(&hole)).unwrap();
        assert_cut(&outer, &[hole], &pieces);
        assert!(pieces.len() <= MAX_PIECES);
        let two = [sq(1000.0, 1000.0, 3000.0, 3000.0), sq(5000.0, 4000.0, 8000.0, 8000.0)];
        let big = sq(0.0, 0.0, 10000.0, 10000.0);
        assert_cut(&big, &two, &split_holes(&big, &two).unwrap());
        // A courtyard against a side of the footprint is a notch, cut all the same.
        let notch = sq(0.0, 3000.0, 2000.0, 5000.0);
        assert!(
            split_holes(&big, std::slice::from_ref(&notch))
                .is_none_or(|p| (p.iter().map(|x| area(&x.ring)).sum::<f64>() - (1e8 - 4e6)).abs() < 1.0)
        );
        // No courtyard: the footprint, in the pieces it takes to make it convex.
        let plain = split_holes(&sq(0.0, 0.0, 4000.0, 3000.0), &[]).unwrap();
        assert_eq!((plain.len(), plain[0].cut.len()), (1, 0));
    }

    #[test]
    fn what_cannot_be_cut_is_none_and_never_a_panic() {
        let big = sq(0.0, 0.0, 10000.0, 10000.0);
        // Outside the footprint, across its side, inside another courtyard, as large as it, and empty.
        assert!(split_holes(&big, &[sq(20000.0, 0.0, 22000.0, 2000.0)]).is_none());
        assert!(split_holes(&big, &[sq(8000.0, 8000.0, 12000.0, 12000.0)]).is_none());
        assert!(split_holes(&big, &[sq(1000.0, 1000.0, 9000.0, 9000.0), sq(2000.0, 2000.0, 3000.0, 3000.0)]).is_none());
        assert!(split_holes(&big, std::slice::from_ref(&big)).is_none());
        assert!(split_holes(&[], &[]).is_none());
        assert!(split_holes(&big, &[vec![P2(1.0, 1.0)]]).is_none());
        for bad in [f64::NAN, f64::INFINITY, 1e300] {
            assert!(split_holes(&[P2(0.0, 0.0), P2(bad, 0.0), P2(0.0, 5.0)], &[]).is_none());
        }
        // A bow tie.
        assert!(split_holes(&[P2(0.0, 0.0), P2(10.0, 10.0), P2(10.0, 0.0), P2(0.0, 10.0)], &[]).is_none_or(|p| p.len() <= MAX_PIECES));
        // A courtyard with very many corners makes too many pieces.
        assert!(split_holes(&circle(0.0, 0.0, 50000.0, 200), &[circle(0.0, 0.0, 20000.0, 150)]).is_none_or(|p| p.len() <= MAX_PIECES));
    }

    #[test]
    fn pieces_side_by_side_join_into_their_outline_and_its_holes() {
        let r = |x0: f64, y0: f64, x1: f64, y1: f64| vec![P2(x0, y0), P2(x1, y0), P2(x1, y1), P2(x0, y1)];
        // An L of three pieces, one side of the first against two of the others', one piece given clockwise.
        let mut back = r(0.0, 100.0, 50.0, 200.0);
        back.reverse();
        let l = joined(&[r(0.0, 0.0, 300.0, 100.0), back, r(50.0, 100.0, 100.0, 200.0)]).unwrap();
        assert_eq!((l.len(), l[0].len(), l[0][0].len()), (1, 1, 6), "one outline of six corners: {l:?}");
        assert!((area(&l[0][0]) - 40000.0).abs() < 1e-6);
        // A ring of four round a hole, and a piece apart.
        let round = [r(0.0, 0.0, 300.0, 100.0), r(0.0, 200.0, 300.0, 300.0), r(0.0, 100.0, 100.0, 200.0), r(200.0, 100.0, 300.0, 200.0)];
        let mut all = round.to_vec();
        all.push(r(1000.0, 0.0, 1100.0, 100.0));
        let got = joined(&all).unwrap();
        assert_eq!(got.len(), 2, "{got:?}");
        let holed = got.iter().find(|g| g.len() == 2).expect("one with the hole");
        assert!((area(&holed[0]) - 90000.0).abs() < 1e-6 && (area(&holed[1]) + 10000.0).abs() < 1e-6, "{holed:?}");
        // Two that touch at a corner stay two.
        assert_eq!(joined(&[r(0.0, 0.0, 100.0, 100.0), r(100.0, 100.0, 200.0, 200.0)]).unwrap().len(), 2);
    }
}
