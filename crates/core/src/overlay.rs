//! Regions in plan put together from lines that cross: the edges of any shapes, cut where they meet, and kept where what
//! `inside` says changes from one side to the other. What is over the setbacks, and what several outlines cover together, are
//! worked out with it ([`crate::site::limits`]).
//!
//! The corners go on a 0.01 mm grid, so lines that end in one place join there.

use std::collections::{BTreeMap, HashSet};

use crate::geom::{self, P2, Region};

/// The grid the corners go on, mm.
const GRID: f64 = 0.01;
/// How far either side of an edge is asked what lies there, mm.
const ASIDE: f64 = 0.05;
/// The least area of a region or a hole kept, mm²: less is where two edges all but lie on each other.
const LEAST: f64 = 100.0;
/// The most edges taken.
pub const MAX_EDGES: usize = 40_000;

type Key = (i64, i64);

fn key(p: P2) -> Key {
    ((p.0 / GRID).round() as i64, (p.1 / GRID).round() as i64)
}

fn at(k: Key) -> P2 {
    P2(k.0 as f64 * GRID, k.1 as f64 * GRID)
}

/// The regions for whose points `inside` holds, where it changes only across `edges`: each an outline counter-clockwise and the
/// holes in it, the widest first.
pub fn regions(edges: &[(P2, P2)], inside: &dyn Fn(P2) -> bool) -> Result<Vec<Region>, String> {
    if edges.len() > MAX_EDGES {
        return Err(format!("{} edges are more than the {MAX_EDGES} that can be put together", edges.len()));
    }
    let mut edges: Vec<(P2, P2)> = edges
        .iter()
        .filter(|(a, b)| a.is_finite() && b.is_finite() && key(*a) != key(*b))
        .map(|(a, b)| (at(key(*a)), at(key(*b))))
        .collect();
    edges.sort_by(|x, y| x.0.0.min(x.1.0).total_cmp(&y.0.0.min(y.1.0)));
    let cuts = cuts(&edges);
    // Each piece once, whichever way round and however many edges run along it.
    let mut pieces: HashSet<(Key, Key)> = HashSet::new();
    let mut next: BTreeMap<Key, Vec<Key>> = BTreeMap::new();
    for ((a, b), ts) in edges.iter().zip(cuts) {
        let mut ks: Vec<Key> = ts.iter().map(|t| key(*a + (*b - *a) * *t)).collect();
        ks.dedup();
        for w in ks.windows(2) {
            let &[p, q] = w else { continue };
            if p == q || !pieces.insert((p.min(q), p.max(q))) {
                continue;
            }
            let (from, to) = (at(p), at(q));
            let mid = (from + to) * 0.5;
            let left = (to - from).perp().unit() * ASIDE;
            match (inside(mid + left), inside(mid - left)) {
                (true, false) => next.entry(p).or_default().push(q),
                (false, true) => next.entry(q).or_default().push(p),
                _ => {}
            }
        }
    }
    let (outers, holes): (Vec<Vec<P2>>, Vec<Vec<P2>>) =
        loops(next).into_iter().filter(|l| geom::area(l).abs() >= LEAST).partition(|l| geom::area(l) > 0.0);
    let mut out: Vec<Region> = outers.into_iter().map(|outer| Region { outer, holes: Vec::new() }).collect();
    out.sort_by(|a, b| geom::area(&b.outer).total_cmp(&geom::area(&a.outer)));
    for h in holes {
        // The narrowest outline it lies in, asked just inside one of its own edges' outer side.
        let Some((a, b)) = geom::ring_edges(&h).next() else { continue };
        let probe = (a + b) * 0.5 + (b - a).perp().unit() * ASIDE;
        if let Some(r) = out.iter_mut().rev().find(|r| geom::contains(&r.outer, probe)) {
            r.holes.push(h);
        }
    }
    Ok(out)
}

/// The region of points in any of `rings`.
pub fn union(rings: &[Vec<P2>]) -> Result<Vec<Region>, String> {
    let boxes: Vec<[f64; 4]> = rings
        .iter()
        .map(|r| {
            r.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| [b[0].min(p.0), b[1].min(p.1), b[2].max(p.0), b[3].max(p.1)])
        })
        .collect();
    let edges: Vec<(P2, P2)> = rings.iter().flat_map(|r| geom::ring_edges(r)).collect();
    regions(&edges, &|p| {
        rings.iter().zip(&boxes).any(|(r, b)| p.0 >= b[0] && p.0 <= b[2] && p.1 >= b[1] && p.1 <= b[3] && geom::contains(r, p))
    })
}

/// How far along each edge it is cut, from 0 to 1, in order: at its ends, where another crosses it and where another ends on it.
fn cuts(edges: &[(P2, P2)]) -> Vec<Vec<f64>> {
    let mut out: Vec<Vec<f64>> = vec![vec![0.0, 1.0]; edges.len()];
    for (i, &(a, b)) in edges.iter().enumerate() {
        let (right, low, high) = (a.0.max(b.0), a.1.min(b.1), a.1.max(b.1));
        for (j, &(c, d)) in edges.iter().enumerate().skip(i + 1) {
            if c.0.min(d.0) > right + GRID {
                break;
            }
            if c.1.min(d.1) > high + GRID || c.1.max(d.1) < low - GRID {
                continue;
            }
            let mut mine = Vec::new();
            let mut its = Vec::new();
            for q in [c, d] {
                if geom::dist_to_segment(q, a, b) <= GRID {
                    mine.push(geom::param_on_segment(q, a, b));
                }
            }
            for q in [a, b] {
                if geom::dist_to_segment(q, c, d) <= GRID {
                    its.push(geom::param_on_segment(q, c, d));
                }
            }
            let (u, v) = (b - a, d - c);
            let across = u.cross(v);
            if across.abs() > 1e-9 * u.length() * v.length() {
                let (s, t) = ((c - a).cross(v) / across, (c - a).cross(u) / across);
                if (0.0..=1.0).contains(&s) && (0.0..=1.0).contains(&t) {
                    mine.push(s);
                    its.push(t);
                }
            }
            if let Some(x) = out.get_mut(i) {
                x.extend(mine);
            }
            if let Some(x) = out.get_mut(j) {
                x.extend(its);
            }
        }
    }
    for ts in &mut out {
        ts.sort_by(f64::total_cmp);
    }
    out
}

/// The closed ways round `next`, each corner to those after it, the region on the left: at a corner two regions touch at, the
/// sharpest turn left, so each is a way of its own. A way that doesn't close is left out.
fn loops(mut next: BTreeMap<Key, Vec<Key>>) -> Vec<Vec<P2>> {
    let mut out = Vec::new();
    while let Some((&start, _)) = next.iter().find(|(_, v)| !v.is_empty()) {
        let mut ring: Vec<Key> = vec![start];
        let mut from: Option<Key> = None;
        let mut here = start;
        loop {
            let Some(ways) = next.get_mut(&here).filter(|w| !w.is_empty()) else {
                ring.clear();
                break;
            };
            let turn = |to: &Key| match from {
                None => 0.0,
                Some(f) => {
                    let (u, v) = (at(here) - at(f), at(*to) - at(here));
                    u.cross(v).atan2(u.dot(v))
                }
            };
            let k = (0..ways.len()).max_by(|&x, &y| turn(&ways[x]).total_cmp(&turn(&ways[y]))).unwrap_or(0);
            let to = ways.swap_remove(k);
            if to == start {
                break;
            }
            ring.push(to);
            from = Some(here);
            here = to;
        }
        next.retain(|_, v| !v.is_empty());
        let ring = straightened(ring.into_iter().map(at).collect());
        if ring.len() >= 3 {
            out.push(ring);
        }
    }
    out
}

/// `ring` without the corners along a straight edge.
fn straightened(ring: Vec<P2>) -> Vec<P2> {
    let n = ring.len();
    (0..n)
        .filter(|&i| {
            let (a, b, c) = (ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n]);
            geom::dist_to_segment(b, a, c) > 2.0 * GRID
        })
        .map(|i| ring[i])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f64, y: f64, w: f64, h: f64) -> Vec<P2> {
        vec![P2(x, y), P2(x + w, y), P2(x + w, y + h), P2(x, y + h)]
    }

    #[test]
    fn a_union_counts_what_shapes_share_once_and_keeps_the_hole_between_them() {
        let two = union(&[rect(0.0, 0.0, 1000.0, 1000.0), rect(500.0, 500.0, 1000.0, 1000.0)]).unwrap();
        assert_eq!(two.len(), 1);
        assert!((two[0].area() - 1_750_000.0).abs() < 1.0, "{}", two[0].area());
        // Side by side, along one edge: one rectangle of four corners.
        let row = union(&[rect(0.0, 0.0, 1000.0, 1000.0), rect(1000.0, 0.0, 500.0, 1000.0)]).unwrap();
        assert_eq!((row.len(), row[0].outer.len()), (1, 4), "{row:?}");
        // Four walls round a court.
        let court = [
            rect(0.0, 0.0, 5000.0, 200.0),
            rect(0.0, 4800.0, 5000.0, 200.0),
            rect(0.0, 0.0, 200.0, 5000.0),
            rect(4800.0, 0.0, 200.0, 5000.0),
        ];
        let court = union(&court).unwrap();
        assert_eq!((court.len(), court[0].holes.len()), (1, 1));
        assert!((court[0].area() - (25.0e6 - 4600.0 * 4600.0)).abs() < 1.0);
        // Apart, and one the other way round.
        let mut back = rect(3000.0, 0.0, 1000.0, 1000.0);
        back.reverse();
        assert_eq!(union(&[rect(0.0, 0.0, 1000.0, 1000.0), back]).unwrap().len(), 2);
        // Touching at a corner: two regions, not one that crosses itself.
        assert_eq!(union(&[rect(0.0, 0.0, 1000.0, 1000.0), rect(1000.0, 1000.0, 1000.0, 1000.0)]).unwrap().len(), 2);
        assert!(union(&[]).unwrap().is_empty());
    }
}
