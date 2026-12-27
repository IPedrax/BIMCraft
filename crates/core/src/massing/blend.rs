//! A common set of corners for two outlines with different point counts. These extra points live only while computing
//! the loft. In particular a face number is always an edge of the original footprint.

use crate::geom::{self, P2};

pub(super) struct Profile {
    pub points: Vec<P2>,
    /// Indices of the original corners in points, with the closing corner at points.len().
    pub corners: Vec<usize>,
}

/// Distance around a closed ring as a fraction of its perimeter, including the return to its first corner.
fn fractions(ring: &[P2]) -> Vec<f64> {
    let mut total = 0.0;
    let mut lengths = vec![0.0];
    for (a, b) in geom::ring_edges(ring) {
        total += a.dist(b);
        lengths.push(total);
    }
    if total > 0.0 {
        for d in &mut lengths {
            *d /= total;
        }
    }
    lengths
}

/// Merge the two ordered lists in one pass. Each corner splits the opposite edge at the corresponding distance.
/// Equal counts keep their explicit point-to-point pairing, even when the edge lengths differ.
pub(super) fn pair(bottom: &[P2], top: &[P2]) -> Option<(Profile, Profile)> {
    if bottom.len() == top.len() || bottom.is_empty() || top.is_empty() {
        return None;
    }
    let (a, b) = (fractions(bottom), fractions(top));
    let start = |p| Profile { points: vec![p], corners: vec![0] };
    let (mut base, mut crown) = (start(bottom[0]), start(top[0]));
    let (mut i, mut j) = (0, 0);
    // Keep an authored corner exactly. Coalesce only roundoff at a shared fraction.
    let split = |ring: &[P2], at: &[f64], i: usize, t: f64| {
        let span = at[i + 1] - at[i];
        let f = if span > 0.0 { (t - at[i]) / span } else { 0.0 };
        ring[i] + (ring[(i + 1) % ring.len()] - ring[i]) * f
    };
    while i + 1 < bottom.len() || j + 1 < top.len() {
        let (u, v) = (a[i + 1], b[j + 1]);
        let (last_a, last_b) = (i + 1 == bottom.len(), j + 1 == top.len());
        let together = (u - v).abs() <= 1e-12;
        let take_a = last_b || (!last_a && (together || u < v));
        let take_b = !take_a || (!last_b && together);
        if take_a {
            i += 1;
            base.corners.push(base.points.len());
            base.points.push(bottom[i]);
        } else {
            base.points.push(split(bottom, &a, i, v));
        }
        if take_b {
            j += 1;
            crown.corners.push(crown.points.len());
            crown.points.push(top[j]);
        } else {
            crown.points.push(split(top, &b, j, u));
        }
    }
    base.corners.push(base.points.len());
    crown.corners.push(crown.points.len());
    Some((base, crown))
}

impl Profile {
    /// Triangulate the original corners so a roundoff error on a diagonal can't turn a straight run into a sliver.
    /// Where a triangle borders split edges, fan its perimeter from the centre to match every side seam exactly.
    pub fn cap(&self, ring: &[P2], mut emit: impl FnMut([P2; 3])) {
        for tri in geom::triangulate(ring) {
            let [a, b, c] = tri.map(|i| ring[i]);
            let [i, j, k] = tri;
            let spans = [(i, j), (j, k), (k, i)].map(|(from, to)| {
                let start = self.corners[from];
                let end = if (from + 1) % ring.len() == to { self.corners[from + 1] } else { start + 1 };
                (start..end, to)
            });
            if spans.iter().all(|(s, _)| s.len() == 1) {
                emit([a, b, c]);
                continue;
            }
            let centre = (a + b + c) * (1.0 / 3.0);
            for (s, to) in spans {
                let end = s.end;
                for l in s {
                    let next = if l + 1 == end { ring[to] } else { self.points[l + 1] };
                    emit([self.points[l], next, centre]);
                }
            }
        }
    }
}

/// A moving corner touches the opposite segment when the vectors from it to the ends line up and point opposite
/// ways. Their cross product is quadratic in height. Solving it also catches a crossing between two strip heights.
fn touches(p: P2, q: P2, top_p: P2, top_q: P2) -> bool {
    let (u, v) = (top_p - p, top_q - q);
    let (a, b, c) = (u.cross(v), p.cross(v) + u.cross(q), p.cross(q));
    let inside = |t: f64| (0.0..=1.0).contains(&t) && (p + u * t).dot(q + v * t) <= 0.0;
    if a == 0.0 {
        if b != 0.0 {
            return inside(-c / b);
        }
        // If they stay collinear, test the minimum of the dot product.
        let k = u.dot(v);
        return c == 0.0 && (inside(0.0) || inside(1.0) || (k > 0.0 && inside(-(p.dot(v) + u.dot(q)) / (2.0 * k))));
    }
    let d = b * b - 4.0 * a * c;
    if d < 0.0 {
        return false;
    }
    // Compute the second root from the product of the roots to avoid cancellation.
    let r = -0.5 * (b + d.sqrt().copysign(b));
    inside(r / a) || (r != 0.0 && inside(c / r))
}

/// Two initially disjoint edges first meet at an endpoint of one of them. Only compare non-neighbours whose
/// swept boxes overlap. Remove the common shift between the first corners before bounding the motion.
pub(super) fn crosses(bottom: &[P2], top: &[P2]) -> bool {
    let n = bottom.len();
    let shift = top[0] - bottom[0];
    let mut bounds: Vec<_> = (0..n)
        .map(|i| {
            let j = (i + 1) % n;
            let points = [bottom[i], bottom[j], top[i] - shift, top[j] - shift];
            let xs = points.map(|p| p.0);
            let ys = points.map(|p| p.1);
            let min = |v: [f64; 4]| v.into_iter().fold(f64::INFINITY, f64::min);
            let max = |v: [f64; 4]| v.into_iter().fold(f64::NEG_INFINITY, f64::max);
            (min(xs), max(xs), min(ys), max(ys), i)
        })
        .collect();
    bounds.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let hit = |p: usize, a: usize, b: usize| touches(bottom[a] - bottom[p], bottom[b] - bottom[p], top[a] - top[p], top[b] - top[p]);
    for (k, &(_, right, lo, hi, a)) in bounds.iter().enumerate() {
        let b = (a + 1) % n;
        for &(left, _, y0, y1, c) in &bounds[k + 1..] {
            if left > right {
                break;
            }
            let d = (c + 1) % n;
            if y0 > hi || y1 < lo || a == d || b == c {
                continue;
            }
            if geom::crossing(bottom[a], bottom[b], bottom[c], bottom[d]).is_some()
                || hit(a, c, d)
                || hit(b, c, d)
                || hit(c, a, b)
                || hit(d, a, b)
            {
                return true;
            }
        }
    }
    false
}
