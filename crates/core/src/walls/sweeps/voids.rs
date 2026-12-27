//! Where a wall's real voids cut a sweep: the voids of its doors' and windows' families, a face-hosted component's (a niche,
//! a drain), and a cutter's from Cut Geometry, each in its own shape. A sweep's origin line, just inside the face it runs on,
//! is followed through each void's closed mesh; where the line is inside, the void cuts the sweep. A void on the wall's
//! other face never reaches the line, so it leaves the sweep whole.

use super::{Element, Id, Index, Model, P2, Wall};
use crate::view3d::P3;
use crate::walls::Axis;

/// How far inside the face the origin line is followed, mm: a void that stops at the face still cuts, one that stops short
/// of it (a niche on the other face) doesn't.
pub(super) const INSET: f64 = 1.0;

/// The most triangles of voids one sweep is followed through, so a hostile file can't stall a drawing: the voids past it leave
/// the sweep whole.
const MAX_VOID_TRIANGLES: usize = 200_000;

type Tri = [P3; 3];

/// What cuts a wall's sweeps, worked out once for all of them: a family's voids cost more to make than to follow a line through.
pub(in crate::walls) struct Cuts {
    /// Its doors' and windows' holes.
    pub(super) holes: Vec<Opened>,
    /// Its real voids: those of its doors' and windows' families, and those of what is hosted on its faces or cuts it.
    pub(super) voids: Vec<Vec<Tri>>,
    /// Whether a door's hole counts down to the floor it opens onto, so that it stops a baseboard whatever its sill: always, but
    /// for [`super::built_sweeps_under_doors`].
    pub(super) doors_to_floor: bool,
}

/// A door's or window's hole in a wall.
pub(super) struct Opened {
    pub(super) hole: super::super::Hole,
    pub(super) door: bool,
    /// Where its family's own voids, which cut the wall in place of the hole's rectangle, begin over its middle: none where it
    /// has no voids. A door's may start over its bottom, a threshold left under them.
    pub(super) voided: Option<f64>,
}

impl Cuts {
    pub(in crate::walls) fn of(m: &Model, id: Id, w: &Wall, index: Option<&Index>) -> Self {
        let axis = Axis::of(w);
        let mut voids = Vec::new();
        let mut holes = Vec::new();
        for e in super::super::openings_of(m, id, index) {
            let (Element::Door(o) | Element::Window(o)) = e else { continue };
            let Some(hole) = super::super::hole(m, w, e, o) else { continue };
            let own = m.opening_voids(e);
            let voided = (!own.is_empty()).then(|| {
                let s = (hole.s0 + hole.s1) / 2.0;
                let (mid, u) = (axis.at(s, 0.0), axis.tangent(s));
                own.iter()
                    .filter(|v| {
                        let along = |q: &P3| (P2(q[0], q[1]) - mid).dot(u);
                        v.iter().flatten().any(|q| along(q) < 0.0) && v.iter().flatten().any(|q| along(q) > 0.0)
                    })
                    .flatten()
                    .flatten()
                    .map(|q| q[2])
                    .fold(None, |lo: Option<f64>, z| Some(lo.map_or(z, |lo| lo.min(z))))
                    .unwrap_or(hole.bottom)
            });
            holes.push(Opened { hole, door: matches!(e, Element::Door(_)), voided });
            voids.extend(own);
        }
        voids.extend(m.hosted_voids(id).into_iter().flat_map(|(_, v)| v));
        Cuts { holes, voids, doors_to_floor: true }
    }
}

fn sub(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: P3, b: P3) -> P3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Where the line `o + d·t` meets triangle `tri`, as its `t` (Möller and Trumbore's test); none when it runs along it.
fn meets(o: P3, d: P3, [a, b, c]: &Tri) -> Option<f64> {
    let (e1, e2) = (sub(*b, *a), sub(*c, *a));
    let p = cross(d, e2);
    let det = dot(e1, p);
    if det.abs() < 1e-12 {
        return None;
    }
    let inv = 1.0 / det;
    let s = sub(o, *a);
    let u = dot(s, p) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = cross(s, e1);
    let v = dot(d, q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = dot(e2, q) * inv;
    t.is_finite().then_some(t)
}

/// Whether `p` is inside closed mesh `tris`: a ray from it, in a direction no face of a model lines up with, crosses it an
/// odd number of times.
fn inside(p: P3, tris: &[Tri]) -> bool {
    const RAY: P3 = [0.371_390_676, 0.557_086_015, 0.742_781_353];
    tris.iter().filter(|t| meets(p, RAY, t).is_some_and(|t| t > 1e-9)).count() % 2 == 1
}

/// The corners of the box round `pts`.
fn bounds(pts: impl Iterator<Item = P3>) -> (P3, P3) {
    pts.fold(([f64::MAX; 3], [f64::MIN; 3]), |(lo, hi), q| {
        ([lo[0].min(q[0]), lo[1].min(q[1]), lo[2].min(q[2])], [hi[0].max(q[0]), hi[1].max(q[1]), hi[2].max(q[2])])
    })
}

/// The stretches of the line through `line`'s points (each with its station along the sweep, in order) that lie inside the
/// closed mesh `tris`, as stations: cut where the line crosses its faces, and each piece between kept when its middle is
/// inside.
pub(super) fn inside_along(line: &[(f64, P3)], tris: &[Tri]) -> Vec<(f64, f64)> {
    let (Some(first), Some(last)) = (line.first(), line.last()) else { return Vec::new() };
    let (lo, hi) = bounds(tris.iter().flatten().copied());
    let (a, b) = bounds(line.iter().map(|(_, p)| *p));
    if (0..3).any(|k| b[k] < lo[k] - 1e-6 || a[k] > hi[k] + 1e-6) {
        return Vec::new();
    }
    let mut cuts = vec![first.0, last.0];
    for pair in line.windows(2) {
        let &[(s0, p0), (s1, p1)] = pair else { continue };
        // A curved wall's line is many short pieces, and most of them are nowhere near the void.
        if (0..3).any(|k| p0[k].max(p1[k]) < lo[k] - 1e-6 || p0[k].min(p1[k]) > hi[k] + 1e-6) {
            continue;
        }
        let d = sub(p1, p0);
        cuts.extend(tris.iter().filter_map(|t| meets(p0, d, t)).filter(|t| (0.0..=1.0).contains(t)).map(|t| s0 + (s1 - s0) * t));
    }
    cuts.sort_by(f64::total_cmp);
    cuts.dedup_by(|x, y| (*x - *y).abs() < 1e-6);
    // The point at station `s`, between the line's points.
    let at = |s: f64| -> P3 {
        let k = line.partition_point(|(t, _)| *t < s).clamp(1, line.len().saturating_sub(1).max(1));
        let ((s0, p0), (s1, p1)) = (line[k - 1], line[k.min(line.len() - 1)]);
        let f = if s1 - s0 > 1e-12 { (s - s0) / (s1 - s0) } else { 0.0 };
        [p0[0] + (p1[0] - p0[0]) * f, p0[1] + (p1[1] - p0[1]) * f, p0[2] + (p1[2] - p0[2]) * f]
    };
    let mut out: Vec<(f64, f64)> = Vec::new();
    for pair in cuts.windows(2) {
        let &[u, v] = pair else { continue };
        if v - u <= 1e-6 || !inside(at((u + v) / 2.0), tris) {
            continue;
        }
        match out.last_mut() {
            Some(last) if (last.1 - u).abs() < 1e-6 => last.1 = v,
            _ => out.push((u, v)),
        }
    }
    out
}

/// Where both `a` and `b` hold, each a list of stretches in order.
pub(super) fn both(a: &[(f64, f64)], b: &[(f64, f64)]) -> Vec<(f64, f64)> {
    a.iter().flat_map(|(p, q)| b.iter().map(move |(r, s)| (p.max(*r), q.min(*s)))).filter(|(x, y)| y > x).collect()
}

/// The stretches of a sweep's origin line that `voids` cut: where the line `over` (just above the origin) is inside one, and,
/// unless the profile reaches up from its origin, where `under` (just below it) is too, as an opening's edge rule has it.
pub(super) fn cut_by(voids: &[Vec<Tri>], over: &[(f64, P3)], under: Option<&[(f64, P3)]>) -> Vec<(f64, f64)> {
    let mut used = 0;
    let mut out = Vec::new();
    for v in voids {
        used += v.len();
        if used > MAX_VOID_TRIANGLES {
            break;
        }
        let above = inside_along(over, v);
        if above.is_empty() {
            continue;
        }
        out.extend(match under {
            Some(under) => both(&above, &inside_along(under, v)),
            None => above,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A box from `lo` to `hi`, its faces outward.
    fn cube(lo: P3, hi: P3) -> Vec<Tri> {
        let p = |i: usize| {
            [if i & 1 == 0 { lo[0] } else { hi[0] }, if i & 2 == 0 { lo[1] } else { hi[1] }, if i & 4 == 0 { lo[2] } else { hi[2] }]
        };
        let quads = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
        quads.iter().flat_map(|[a, b, c, d]| [[p(*a), p(*b), p(*c)], [p(*a), p(*c), p(*d)]]).collect()
    }

    #[test]
    fn a_line_through_a_box_is_inside_it_between_its_faces_and_a_line_past_it_never() {
        let b = cube([1000.0, -100.0, 900.0], [2000.0, 100.0, 1500.0]);
        let line = [(0.0, [0.0, 99.0, 1200.0]), (5000.0, [5000.0, 99.0, 1200.0])];
        let got = inside_along(&line, &b);
        assert_eq!(got.len(), 1, "{got:?}");
        assert!((got[0].0 - 1000.0).abs() < 1e-6 && (got[0].1 - 2000.0).abs() < 1e-6, "{got:?}");
        // Over it, beside it and starting inside it.
        assert!(inside_along(&[(0.0, [0.0, 99.0, 1600.0]), (5000.0, [5000.0, 99.0, 1600.0])], &b).is_empty());
        assert!(inside_along(&[(0.0, [0.0, 101.0, 1200.0]), (5000.0, [5000.0, 101.0, 1200.0])], &b).is_empty());
        let from = inside_along(&[(0.0, [1500.0, 0.0, 1200.0]), (10.0, [2500.0, 0.0, 1200.0])], &b);
        assert!(from.len() == 1 && from[0].0.abs() < 1e-6 && (from[0].1 - 5.0).abs() < 1e-6, "{from:?}");
        // On a bent line: stations, not distances, come back.
        let bent = [(0.0, [0.0, 0.0, 1200.0]), (1.0, [1500.0, 0.0, 1200.0]), (2.0, [1500.0, 0.0, 3000.0])];
        let up = inside_along(&bent, &b);
        assert!(up.len() == 1 && (up[0].0 - 2.0 / 3.0).abs() < 1e-6 && (up[0].1 - 1.0 - 300.0 / 1800.0).abs() < 1e-6, "{up:?}");
    }

    #[test]
    fn both_keeps_only_what_two_lists_share() {
        assert_eq!(both(&[(0.0, 10.0), (20.0, 30.0)], &[(5.0, 25.0)]), vec![(5.0, 10.0), (20.0, 25.0)]);
        assert!(both(&[(0.0, 1.0)], &[(1.0, 2.0)]).is_empty());
    }
}
