//! A toposolid by points (Site > Toposolid > By Points, WP1): its outline is the points' convex hull or a concave hull
//! (alpha shape) whose edges are no longer than the concavity, and every corner of the outline carries a point at the
//! surface's height there, so no edge drops to the flat top ([the site](../../../../docs/areas/site.md#toposolid-by-points)).

use std::collections::BTreeMap;

use crate::geom::{self, P2};
use crate::model::{ShapePoint, TOL};
use crate::site::surface::{self, Options};
use crate::triangulation::{self, Triangulation};

/// The refusal when fewer than three points, or only points on one line, are given.
pub const TOO_FEW: &str = "A toposolid by points needs at least three points that are not in one line";

/// How the outline round the points is shaped.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Outline {
    /// The convex hull round the points.
    #[default]
    Hull,
    /// A concave hull (alpha shape): its outline's edges are at most `concavity` mm long.
    Concave,
}

impl Outline {
    /// `outline` as a command names it: `hull` or `concave`.
    pub fn parse(name: &str) -> Option<Outline> {
        match name {
            "hull" => Some(Outline::Hull),
            "concave" => Some(Outline::Concave),
            _ => None,
        }
    }
}

/// `points` with repeated plan positions (within [`TOL`]) kept once, sorted by x then y: each keeps the first position
/// in that order and the mean height of those merged onto it.
fn unique_points(points: &[[f64; 3]]) -> Vec<[f64; 3]> {
    let mut sorted: Vec<[f64; 3]> = points.to_vec();
    sorted.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    let cell = |p: P2| ((p.0 / TOL).floor() as i64, (p.1 / TOL).floor() as i64);
    let mut out: Vec<[f64; 3]> = Vec::with_capacity(sorted.len());
    let mut zsum: Vec<f64> = Vec::with_capacity(sorted.len());
    let mut count: Vec<usize> = Vec::with_capacity(sorted.len());
    let mut grid: BTreeMap<(i64, i64), Vec<usize>> = BTreeMap::new();
    for [x, y, z] in sorted {
        let q = P2(x, y);
        let (cx, cy) = cell(q);
        let hit = (-1..=1)
            .flat_map(|dx| (-1..=1).map(move |dy| (cx + dx, cy + dy)))
            .filter_map(|k| grid.get(&k))
            .flatten()
            .filter_map(|&i| {
                let p = out.get(i)?;
                let d = P2(p[0], p[1]).dist(q);
                (d <= TOL).then_some((i, d))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)))
            .map(|(i, _)| i);
        if let Some(i) = hit {
            zsum[i] += z;
            count[i] += 1;
        } else {
            let i = out.len();
            out.push([x, y, z]);
            zsum.push(z);
            count.push(1);
            grid.entry((cx, cy)).or_default().push(i);
        }
    }
    for ((p, sum), n) in out.iter_mut().zip(zsum).zip(count) {
        p[2] = sum / n.max(1) as f64;
    }
    out
}

/// The outline round survey `points`: their convex hull, or a concave hull (alpha shape) whose edges are at most
/// `concavity` mm (3× the median nearest-neighbour spacing when none is given). Refused when fewer than three points are
/// given or they lie on one line, and when a concave outline cannot be made one simple ring.
pub fn outline(points: &[[f64; 3]], kind: Outline, concavity: Option<f64>) -> Result<Vec<P2>, String> {
    let unique: Vec<P2> = unique_points(points).iter().map(|p| P2(p[0], p[1])).collect();
    let mut hull = geom::hull(unique.clone());
    if geom::area(&hull) < 0.0 {
        hull.reverse();
    }
    if hull.len() < 3 || geom::area(&hull).abs() <= TOL * TOL {
        return Err(TOO_FEW.into());
    }
    match kind {
        Outline::Hull => Ok(hull),
        Outline::Concave => {
            if let Some(c) = concavity
                && (!c.is_finite() || c <= 0.0)
            {
                return Err(format!("`concavity` must be a length above 0, mm, not {c}"));
            }
            let tri = triangulation::constrained(&hull, &[], &unique, &[])?;
            let limit = match concavity {
                Some(c) => c,
                None => default_concavity(&tri)?,
            };
            alpha(&tri, limit)
        }
    }
}

/// 3× the median distance from a point of `tri` to its nearest neighbour: its shortest incident Delaunay edge.
fn default_concavity(tri: &Triangulation) -> Result<f64, String> {
    let n = tri.points.len();
    let mut nearest = vec![f64::INFINITY; n];
    for [a, b, c] in &tri.triangles {
        for (i, j) in [(*a, *b), (*b, *c), (*c, *a)] {
            let (Some(&p), Some(&q)) = (tri.points.get(i), tri.points.get(j)) else { continue };
            let d = p.dist(q);
            if let Some(slot) = nearest.get_mut(i) {
                *slot = slot.min(d);
            }
            if let Some(slot) = nearest.get_mut(j) {
                *slot = slot.min(d);
            }
        }
    }
    // Every corner of the triangulation in a triangle has a finite nearest edge; should one not, read the nearest of all.
    for (i, d) in nearest.iter_mut().enumerate() {
        if d.is_finite() {
            continue;
        }
        let Some(&p) = tri.points.get(i) else { continue };
        *d = tri.points.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, q)| p.dist(*q)).fold(f64::INFINITY, f64::min);
    }
    let mut ds: Vec<f64> = nearest.into_iter().filter(|d| d.is_finite() && *d > 0.0).collect();
    if ds.is_empty() {
        return Err(TOO_FEW.into());
    }
    ds.sort_by(f64::total_cmp);
    let mid = ds.len() / 2;
    let median = if ds.len() % 2 == 1 { ds[mid] } else { (ds[mid - 1] + ds[mid]) / 2.0 };
    Ok(median * 3.0)
}

/// The boundary of the triangles of `tri` whose every edge is at most `limit` mm: the outer loop, counter-clockwise.
/// Holes are filled (a toposolid's outline is one ring), and the kept triangles must make one connected outline that
/// holds every point of `tri`.
fn alpha(tri: &Triangulation, limit: f64) -> Result<Vec<P2>, String> {
    let at = |i: usize| tri.points.get(i).copied();
    let within = |[a, b, c]: [usize; 3]| -> bool {
        let (Some(pa), Some(pb), Some(pc)) = (at(a), at(b), at(c)) else { return false };
        pa.dist(pb) <= limit + 1e-9 && pb.dist(pc) <= limit + 1e-9 && pc.dist(pa) <= limit + 1e-9
    };
    // Each edge's occurrences among the kept triangles, by its lower corner first: (from, to) of the one and how many.
    let mut edges: BTreeMap<(usize, usize), (usize, usize, usize)> = BTreeMap::new();
    let mut kept = 0usize;
    for t in &tri.triangles {
        if !within(*t) {
            continue;
        }
        kept += 1;
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            let key = (a.min(b), a.max(b));
            let slot = edges.entry(key).or_insert((a, b, 0));
            slot.2 += 1;
        }
    }
    if kept == 0 {
        return Err(format!("`concavity` {limit:.0} mm is too small to outline these points: raise it"));
    }
    // The outline's edges are those in one triangle only, each directed as its triangle turns (interior on the left).
    let mut next: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for &(a, b, count) in edges.values() {
        if count == 1 {
            next.entry(a).or_default().push(b);
        }
    }
    if next.values().any(|v| v.len() != 1) {
        return Err(format!(
            "a concave outline at concavity {limit:.0} mm touches itself: the points make more than one outline, or one at a point; raise it"
        ));
    }
    let mut used = std::collections::BTreeSet::new();
    let mut loops: Vec<(Vec<P2>, f64)> = Vec::new();
    for &start in next.keys() {
        if used.contains(&start) {
            continue;
        }
        let mut ring: Vec<P2> = Vec::new();
        let mut v = start;
        while used.insert(v) {
            let Some(p) = at(v) else { return Err("the concave outline names a corner the triangulation lost".into()) };
            ring.push(p);
            let Some(&w) = next.get(&v).and_then(|n| n.first()) else { break };
            v = w;
        }
        if ring.len() >= 3 {
            let area = geom::area(&ring);
            if area.abs() > 0.0 {
                loops.push((ring, area));
            }
        }
    }
    let outer: Vec<Vec<P2>> = loops.iter().filter(|(_, a)| *a > 0.0).map(|(r, _)| r.clone()).collect();
    match outer.as_slice() {
        [ring] => {
            // Every point must lie in or on the outline: one left out by too tight a concavity says so.
            let on = |q: P2| geom::contains(ring, q) || geom::ring_edges(ring).any(|(a, b)| geom::dist_to_segment(q, a, b) <= TOL);
            if let Some(&q) = tri.points.iter().find(|&&q| !on(q)) {
                return Err(format!(
                    "`concavity` {limit:.0} mm leaves the point at ({:.0}, {:.0}) outside the outline: raise it",
                    q.0, q.1
                ));
            }
            Ok(ring.clone())
        }
        [] => Err(format!("`concavity` {limit:.0} mm makes no outline: raise it")),
        _ => Err(format!("`concavity` {limit:.0} mm splits the points into {} outlines: raise it", outer.len())),
    }
}

/// The shape points for survey `points` inside `boundary`: each survey point at `z` above `base`, and each boundary corner
/// that has no survey point on it at the surface's height there (from `Surface::elevation_at`), so no edge drops to the
/// flat top.
pub fn shape_points(points: &[[f64; 3]], boundary: &[P2], base: f64) -> Result<Vec<ShapePoint>, String> {
    let unique = unique_points(points);
    let mut out: Vec<ShapePoint> =
        unique.iter().map(|[x, y, z]| ShapePoint { at: P2(*x, *y), z: z - base, ..Default::default() }).collect();
    let cell = |p: P2| ((p.0 / TOL).floor() as i64, (p.1 / TOL).floor() as i64);
    let mut grid: BTreeMap<(i64, i64), Vec<usize>> = BTreeMap::new();
    for (i, p) in out.iter().enumerate() {
        grid.entry(cell(p.at)).or_default().push(i);
    }
    let present = |q: P2| {
        let (cx, cy) = cell(q);
        (-1..=1)
            .flat_map(|dx| (-1..=1).map(move |dy| (cx + dx, cy + dy)))
            .filter_map(|k| grid.get(&k))
            .flatten()
            .any(|&i| out.get(i).is_some_and(|p| p.at.dist(q) <= TOL))
    };
    let missing: Vec<P2> = boundary.iter().copied().filter(|c| !present(*c)).collect();
    if missing.is_empty() {
        return Ok(out);
    }
    let surface = surface::build(&unique, &[], &Options { simplify: 0.0, ignore_loops_under: 0.0, boundary: None })?;
    for c in missing {
        let z =
            surface.elevation_at(c).ok_or_else(|| format!("the ground has no height at the outline corner ({:.0}, {:.0})", c.0, c.1))?;
        out.push(ShapePoint { at: c, z: z - base, ..Default::default() });
    }
    Ok(out)
}
