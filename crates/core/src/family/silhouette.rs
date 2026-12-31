//! A code form's solid seen from above: the rings round its upward triangles, so an H column is an H in a plan and a tube
//! has its hole. A solid that is its own hull there, and one whose upward faces lie over one another (a sweep crossing
//! itself, a cup's rim over its foot) or don't join up, is outlined by its hull, which never says less than there is.

use std::collections::HashMap;

use crate::geom::{self, P2};
use crate::view3d::P3;

/// Above this many corners a ring isn't checked for crossing itself: the hull stands for it.
const MAX_CORNERS: usize = 600;

/// The outline of `tris` from above, counter-clockwise, and the holes in it, each clockwise.
pub(super) fn outline(tris: &[[P3; 3]]) -> (Vec<P2>, Vec<Vec<P2>>) {
    let hull = geom::hull(tris.iter().flatten().map(|p| P2(p[0], p[1])).collect());
    match traced(tris, geom::area(&hull)) {
        Some(rings) => rings,
        None => (hull, Vec::new()),
    }
}

/// The rings round the upward triangles, when they cover less than `hull` (its area) and are one simple outline and holes
/// apart from each other within it.
fn traced(tris: &[[P3; 3]], hull: f64) -> Option<(Vec<P2>, Vec<Vec<P2>>)> {
    let up = || tris.iter().map(|t| t.map(|p| P2(p[0], p[1]))).filter(|t| geom::area(t) > 1e-6);
    let covered: f64 = up().map(|t| geom::area(&t)).sum();
    if covered <= 0.0 || covered >= hull * (1.0 - 1e-6) {
        return None;
    }
    // Corners a micron apart are one. An edge two triangles share runs both ways, and leaves neither.
    let key = |p: P2| ((p.0 * 1e3).round() as i64, (p.1 * 1e3).round() as i64);
    let mut at = HashMap::new();
    let mut edges: HashMap<_, i32> = HashMap::new();
    for t in up() {
        for i in 0..3 {
            let (a, b) = (key(t[i]), key(t[(i + 1) % 3]));
            at.entry(a).or_insert(t[i]);
            if a != b {
                *edges.entry((a, b)).or_default() += 1;
                *edges.entry((b, a)).or_default() -= 1;
            }
        }
    }
    let mut next = HashMap::new();
    for ((a, b), n) in edges.into_iter().filter(|(_, n)| *n > 0) {
        // An edge twice over, or two ways on from a corner: faces over one another, or rings that touch.
        if n > 1 || next.insert(a, b).is_some() {
            return None;
        }
    }
    let mut starts: Vec<_> = next.keys().copied().collect();
    starts.sort_unstable();
    let mut rings = Vec::new();
    for start in starts {
        let mut ring = Vec::new();
        let mut a = start;
        while let Some(b) = next.remove(&a) {
            ring.push(*at.get(&a)?);
            a = b;
        }
        if ring.is_empty() {
            continue;
        }
        if a != start {
            return None;
        }
        let ring = geom::corners(&ring);
        if ring.len() < 3 {
            return None;
        }
        rings.push(ring);
    }
    if rings.iter().map(Vec::len).sum::<usize>() > MAX_CORNERS || crossing(&rings) {
        return None;
    }
    let (mut outer, holes): (Vec<_>, Vec<_>) = rings.into_iter().partition(|r| geom::area(r) > 0.0);
    let outer = outer.pop().filter(|_| outer.is_empty())?;
    holes.iter().all(|h| h.iter().all(|p| geom::contains(&outer, *p))).then_some((outer, holes))
}

/// Whether two edges of `rings` cross.
fn crossing(rings: &[Vec<P2>]) -> bool {
    let edges: Vec<_> = rings.iter().flat_map(|r| geom::ring_edges(r)).collect();
    let side = |a: P2, b: P2, p: P2| (b - a).cross(p - a);
    edges.iter().enumerate().any(|(i, &(a, b))| {
        edges.iter().skip(i + 1).any(|&(c, d)| side(a, b, c) * side(a, b, d) < -1e-9 && side(c, d, a) * side(c, d, b) < -1e-9)
    })
}
