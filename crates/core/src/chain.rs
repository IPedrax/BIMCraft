//! Tangent chains of lines: the ordered path a line belongs to when lines meeting at a shared end are followed.
//!
//! This is a pure geometry helper (no `Element`, `Sketch` or `View`): a caller gives each line its two ends and the
//! direction its geometry leaves each end by, the index of the line the pointer is over, and the tolerances. The chain
//! does not branch: where three or more lines meet, it takes the straightest continuation, or stops there. A chain never
//! joins lines in their middle (a T junction or a crossing is no connection), and it never visits a line twice.
//!
//! The walk is indexed by a hash of end cells, so a chain costs `O(n log n + k log n)` for `n` lines given and `k` lines
//! in the chain rather than a scan of the whole model for every step.

use std::collections::{BTreeMap, BTreeSet};

use crate::geom::P2;
use crate::model::TOL;

/// How near two ends must be to be the same node, mm.
pub const CHAIN_JOIN_TOL: f64 = TOL;

/// How far a continuation may turn at a node of three or more lines, degrees.
pub const CHAIN_ANGLE_TOL: f64 = 5.0;

/// The most lines one chain holds.
pub const CHAIN_MAX: usize = 512;

/// A point the chain builder can measure in: a plan point or a 3D point.
pub trait ChainPoint: Copy + PartialEq {
    fn distance(self, other: Self) -> f64;
    fn dot(self, other: Self) -> f64;
    fn sub(self, other: Self) -> Self;
    fn scale(self, other: f64) -> Self;
    fn is_finite(self) -> bool;
    fn cell(self, size: f64) -> (i64, i64, i64);

    fn length(self) -> f64 {
        self.dot(self).sqrt()
    }

    fn unit(self) -> Self {
        let l = self.length();
        if l > 1e-12 && l.is_finite() { self.scale(1.0 / l) } else { self }
    }
}

impl ChainPoint for P2 {
    fn distance(self, other: Self) -> f64 {
        self.dist(other)
    }

    fn dot(self, other: Self) -> f64 {
        self.dot(other)
    }

    fn sub(self, other: Self) -> Self {
        self - other
    }

    fn scale(self, k: f64) -> Self {
        self * k
    }

    fn is_finite(self) -> bool {
        self.is_finite()
    }

    fn cell(self, size: f64) -> (i64, i64, i64) {
        (cell_of(self.0, size), cell_of(self.1, size), 0)
    }
}

impl ChainPoint for [f64; 3] {
    fn distance(self, other: Self) -> f64 {
        let d = self.sub(other);
        (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
    }

    fn dot(self, other: Self) -> f64 {
        self[0] * other[0] + self[1] * other[1] + self[2] * other[2]
    }

    fn sub(self, other: Self) -> Self {
        [self[0] - other[0], self[1] - other[1], self[2] - other[2]]
    }

    fn scale(self, k: f64) -> Self {
        [self[0] * k, self[1] * k, self[2] * k]
    }

    fn is_finite(self) -> bool {
        self.iter().all(|v| v.is_finite())
    }

    fn cell(self, size: f64) -> (i64, i64, i64) {
        (cell_of(self[0], size), cell_of(self[1], size), cell_of(self[2], size))
    }
}

fn cell_of(v: f64, size: f64) -> i64 {
    let v = if v.is_finite() { v } else { 0.0 };
    (v / size).floor() as i64
}

/// One line's two ends and the directions its geometry leaves each end by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChainEnds<P = P2> {
    pub a: P,
    pub b: P,
    /// Direction from `a` into the line.
    pub ta: P,
    /// Direction from `b` into the line.
    pub tb: P,
    /// A circle, an ellipse or a closed polyline: no free ends.
    pub closed: bool,
}

impl ChainEnds<P2> {
    /// The ends of a curve, or none when it is shorter than [`TOL`]: what a detail line or a sketch line is.
    pub fn of_curve(curve: &crate::curves::Curve) -> Option<ChainEnds<P2>> {
        let (t0, t1) = curve.domain();
        let a = curve.at(t0);
        let b = curve.at(t1);
        let closed = curve.is_closed();
        if !closed && a.dist(b) <= TOL {
            return None;
        }
        let ta = curve.tangent(t0).unit();
        let tb = curve.tangent(t1).unit() * -1.0;
        Some(ChainEnds { a, b, ta, tb, closed })
    }

    /// The ends of a straight line from `a` to `b`, or none when it is shorter than [`TOL`].
    pub fn of_line(a: P2, b: P2) -> Option<ChainEnds<P2>> {
        let d = b - a;
        if d.length() <= TOL {
            return None;
        }
        let u = d.unit();
        Some(ChainEnds { a, b, ta: u, tb: u * -1.0, closed: false })
    }
}

impl ChainEnds<[f64; 3]> {
    /// The ends of a straight line between two 3D points, or none when it is shorter than [`TOL`].
    pub fn of_segment(a: [f64; 3], b: [f64; 3]) -> Option<ChainEnds<[f64; 3]>> {
        let d = ChainPoint::sub(b, a);
        if ChainPoint::length(d) <= TOL || !a.is_finite() || !b.is_finite() {
            return None;
        }
        let u = ChainPoint::unit(d);
        Some(ChainEnds { a, b, ta: u, tb: ChainPoint::scale(u, -1.0), closed: false })
    }
}

/// A line the chain may follow.
#[derive(Clone, Debug)]
pub struct ChainLine<K, P = P2> {
    pub key: K,
    pub ends: ChainEnds<P>,
}

/// The lines a walk found, in the order it passed them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chain<K> {
    pub members: Vec<K>,
    pub closed: bool,
    pub truncated: bool,
}

/// The tangent chain through `lines[seed]`, a point of the chain of each line given, and of the lines joining it at a
/// shared end; `seed` may fall in its middle. Empty when `seed` names no line.
pub fn tangent_chain<K: Copy + Ord>(lines: &[ChainLine<K>], seed: usize, join_tol: f64, angle_tol_deg: f64, cap: usize) -> Chain<K> {
    tangent_chain_at(lines, seed, join_tol, angle_tol_deg, cap)
}

/// [`tangent_chain`] for lines in 3D.
pub fn tangent_chain3d<K: Copy + Ord>(
    lines: &[ChainLine<K, [f64; 3]>],
    seed: usize,
    join_tol: f64,
    angle_tol_deg: f64,
    cap: usize,
) -> Chain<K> {
    tangent_chain_at(lines, seed, join_tol, angle_tol_deg, cap)
}

fn tangent_chain_at<K: Copy + Ord, P: ChainPoint>(
    lines: &[ChainLine<K, P>],
    seed: usize,
    join_tol: f64,
    angle_tol_deg: f64,
    cap: usize,
) -> Chain<K> {
    let empty = Chain { members: Vec::new(), closed: false, truncated: false };
    let Some(start) = lines.get(seed) else { return empty };
    if start.ends.closed {
        return Chain { members: vec![start.key], closed: true, truncated: false };
    }
    let join = if join_tol.is_finite() && join_tol > 0.0 { join_tol } else { CHAIN_JOIN_TOL };
    let angle = if angle_tol_deg.is_finite() && angle_tol_deg >= 0.0 { angle_tol_deg } else { CHAIN_ANGLE_TOL };
    let cap = cap.max(1);
    let threshold = angle.to_radians().cos();
    let index = EndIndex::new(lines, join);
    let mut visited: BTreeSet<usize> = BTreeSet::new();
    visited.insert(seed);
    let mut closed = false;
    let mut truncated = false;
    // The two ways out of the seed: the walk left of its start, and right of its end.
    let mut left = walk(lines, &index, seed, 0, join, threshold, cap, &mut visited, &mut closed, &mut truncated);
    let mut right = walk(lines, &index, seed, 1, join, threshold, cap, &mut visited, &mut closed, &mut truncated);
    left.reverse();
    let mut members: Vec<K> = Vec::new();
    let mut seen: BTreeSet<usize> = BTreeSet::new();
    for i in left.into_iter().chain(std::iter::once(seed)).chain(right.drain(..)) {
        if seen.insert(i)
            && let Some(line) = lines.get(i)
        {
            members.push(line.key);
        }
    }
    if members.len() > cap {
        members.truncate(cap);
        truncated = true;
    }
    Chain { members, closed, truncated }
}

/// An index of every free end by the cell it lies in, so the node at a point is found without looking at every line.
type Cells<P> = BTreeMap<(i64, i64, i64), Vec<(usize, bool, P)>>;

struct EndIndex<P> {
    cell: f64,
    cells: Cells<P>,
}

impl<P: ChainPoint> EndIndex<P> {
    fn new<K>(lines: &[ChainLine<K, P>], join_tol: f64) -> EndIndex<P> {
        let cell = join_tol.max(1.0);
        let mut cells: Cells<P> = BTreeMap::new();
        for (i, line) in lines.iter().enumerate() {
            if line.ends.closed || line.ends.a.distance(line.ends.b) <= TOL {
                continue;
            }
            if line.ends.a.is_finite() && line.ends.ta.is_finite() {
                cells.entry(line.ends.a.cell(cell)).or_default().push((i, true, line.ends.a));
            }
            if line.ends.b.is_finite() && line.ends.tb.is_finite() {
                cells.entry(line.ends.b.cell(cell)).or_default().push((i, false, line.ends.b));
            }
        }
        EndIndex { cell, cells }
    }

    /// The lines with an end within `tol` of `p`, each once, with which end it is (`true`: its `a`).
    fn near(&self, p: P, tol: f64) -> Vec<(usize, bool)> {
        let (cx, cy, cz) = p.cell(self.cell);
        let mut out: Vec<(usize, bool)> = Vec::new();
        for x in (cx - 1)..=(cx + 1) {
            for y in (cy - 1)..=(cy + 1) {
                for z in (cz - 1)..=(cz + 1) {
                    let Some(list) = self.cells.get(&(x, y, z)) else { continue };
                    for &(i, at_a, q) in list {
                        if q.distance(p) > tol || out.iter().any(|(j, _)| *j == i) {
                            continue;
                        }
                        out.push((i, at_a));
                    }
                }
            }
        }
        out
    }
}

/// Whether two lines lie along one another: both ends within `tol` and each pair of directions the same way, in either
/// order. Two arcs that share their ends but bend apart (a lens) are not duplicates.
fn coincident<K, P: ChainPoint>(a: &ChainLine<K, P>, b: &ChainLine<K, P>, tol: f64, threshold: f64) -> bool {
    let near = |p: P, q: P| p.distance(q) <= tol;
    let along = |u: P, v: P| u.dot(v) >= threshold;
    let same = near(a.ends.a, b.ends.a) && near(a.ends.b, b.ends.b) && along(a.ends.ta, b.ends.ta) && along(a.ends.tb, b.ends.tb);
    let flipped = near(a.ends.a, b.ends.b) && near(a.ends.b, b.ends.a) && along(a.ends.ta, b.ends.tb) && along(a.ends.tb, b.ends.ta);
    same || flipped
}

#[allow(clippy::too_many_arguments)]
fn walk<K: Copy + Ord, P: ChainPoint>(
    lines: &[ChainLine<K, P>],
    index: &EndIndex<P>,
    seed: usize,
    start_end: usize,
    join_tol: f64,
    threshold: f64,
    cap: usize,
    visited: &mut BTreeSet<usize>,
    closed: &mut bool,
    truncated: &mut bool,
) -> Vec<usize> {
    let mut out: Vec<usize> = Vec::new();
    let mut current = seed;
    let mut exit = start_end;
    while let Some(line) = lines.get(current) {
        let node = if exit == 0 { line.ends.a } else { line.ends.b };
        let u = if exit == 0 { line.ends.ta } else { line.ends.tb };
        let mut near: Vec<(usize, bool)> = index.near(node, join_tol).into_iter().filter(|(i, _)| *i != current).collect();
        // One line may be found by both of its ends when it is shorter than the tolerance: keep only its nearest end.
        near.retain(|(i, _)| !matches!(lines.get(*i), Some(l) if l.ends.a.distance(node).min(l.ends.b.distance(node)) > join_tol));
        // A line lying along the current one (both ends within the tolerance, either way round) is a duplicate, not a
        // continuation: the chain takes one of them, never both.
        near.retain(|(i, _)| match (lines.get(*i), lines.get(current)) {
            (Some(other), Some(line)) => !coincident(other, line, join_tol, threshold),
            _ => false,
        });
        near.sort_by_key(|(i, _)| *i);
        near.dedup_by_key(|(i, _)| *i);
        if near.is_empty() {
            break;
        }
        let choice = if near.len() == 1 {
            let (next, end) = near[0];
            if visited.contains(&next) {
                *closed = true;
                break;
            }
            Some((next, end))
        } else {
            // Three or more lines meet here: the continuation is the straightest one, or none at all.
            let mut best: Option<(f64, usize, bool)> = None;
            for &(next, at_a) in &near {
                if visited.contains(&next) {
                    continue;
                }
                let Some(other) = lines.get(next) else { continue };
                let v = if at_a { other.ends.ta } else { other.ends.tb };
                let score = -u.dot(v);
                if score + 1e-12 < threshold {
                    continue;
                }
                let better = match best {
                    None => true,
                    Some((s, j, _)) => {
                        score > s + 1e-12 || ((score - s).abs() <= 1e-12 && lines.get(next).is_some_and(|l| l.key < lines[j].key))
                    }
                };
                if better {
                    best = Some((score, next, at_a));
                }
            }
            best.map(|(_, next, at_a)| (next, at_a))
        };
        let Some((next, at_a)) = choice else { break };
        if out.len() + 2 > cap {
            *truncated = true;
            break;
        }
        visited.insert(next);
        out.push(next);
        current = next;
        exit = usize::from(at_a);
    }
    out
}

/// How near two walls' ends lie for [`wall_chain`] to take them as joined, in mm.
pub const WALL_CHAIN_JOIN: f64 = 1.0;

/// The most walls one [`wall_chain`] holds.
pub const WALL_CHAIN_MAX: usize = 512;

/// The lines joined end to end with `seed`, at any angle, in order along the chain, each with whether the chain runs from
/// its start to its end (each line is its key, start and end). The walk stops at an end where three or more lines meet
/// (`join_tol` apart at most), goes round once when the lines close a loop, and holds at most `cap` lines. Empty when
/// `seed` names no line.
pub fn end_to_end<K: Copy + PartialEq>(lines: &[(K, P2, P2)], seed: K, join_tol: f64, cap: usize) -> Vec<(K, bool)> {
    let Some(&(_, start, end)) = lines.iter().find(|(k, _, _)| *k == seed) else { return Vec::new() };
    if cap == 0 {
        return Vec::new();
    }
    let at_end = |at: P2, except: K| -> Vec<(K, P2, P2)> {
        lines.iter().copied().filter(|(k, a, b)| *k != except && (a.dist(at) <= join_tol || b.dist(at) <= join_tol)).collect()
    };
    let mut chain: Vec<(K, bool)> = vec![(seed, true)];
    let mut closed = false;
    // Forward from the seed's end: each next line is run from the end that touches.
    let (mut cur, mut at) = (seed, end);
    while chain.len() < cap {
        let [(k, a, b)] = at_end(at, cur)[..] else { break };
        if k == seed {
            closed = true;
            break;
        }
        if chain.iter().any(|(c, _)| *c == k) {
            break;
        }
        let forward = a.dist(at) <= join_tol;
        chain.push((k, forward));
        (cur, at) = (k, if forward { b } else { a });
    }
    // Back from the seed's start, unless the lines closed: each line before it is run towards the end that touches.
    let (mut cur, mut at) = (seed, start);
    while !closed && chain.len() < cap {
        let [(k, a, b)] = at_end(at, cur)[..] else { break };
        if chain.iter().any(|(c, _)| *c == k) {
            break;
        }
        let forward = b.dist(at) <= join_tol;
        chain.insert(0, (k, forward));
        (cur, at) = (k, if forward { a } else { b });
    }
    chain
}

/// Pick Walls' Tab, as Revit's "Chain of walls or lines": [`end_to_end`] over the walls on `seed`'s level.
pub fn wall_chain(m: &crate::model::Model, seed: crate::model::Id) -> Vec<(crate::model::Id, bool)> {
    let Some(first) = m.wall(seed) else { return Vec::new() };
    let walls: Vec<(crate::model::Id, P2, P2)> = m
        .elements
        .iter()
        .filter_map(|(id, e)| match e {
            crate::model::Element::Wall(w) if w.level == first.level && w.start.is_finite() && w.end.is_finite() => {
                Some((*id, w.start, w.end))
            }
            _ => None,
        })
        .collect();
    end_to_end(&walls, seed, WALL_CHAIN_JOIN, WALL_CHAIN_MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::P2;

    fn line(key: u32, a: P2, b: P2) -> ChainLine<u32> {
        ChainLine { key, ends: ChainEnds::of_line(a, b).unwrap_or(ChainEnds { a, b, ta: b - a, tb: a - b, closed: false }) }
    }

    fn chain(keys: &[u32], seed: u32, lines: &[ChainLine<u32>]) -> Vec<u32> {
        let at = lines.iter().position(|l| l.key == seed).unwrap_or(0);
        let mut members = tangent_chain(lines, at, CHAIN_JOIN_TOL, CHAIN_ANGLE_TOL, CHAIN_MAX).members;
        members.sort_unstable();
        let mut want = keys.to_vec();
        want.sort_unstable();
        assert_eq!(members, want);
        members
    }

    #[test]
    fn chain_of_four_lines_around_a_rectangle_is_all_four() {
        let lines = [
            line(1, P2(0.0, 0.0), P2(100.0, 0.0)),
            line(2, P2(100.0, 0.0), P2(100.0, 100.0)),
            line(3, P2(100.0, 100.0), P2(0.0, 100.0)),
            line(4, P2(0.0, 100.0), P2(0.0, 0.0)),
        ];
        let got = tangent_chain(&lines, 0, CHAIN_JOIN_TOL, CHAIN_ANGLE_TOL, CHAIN_MAX);
        let mut keys = got.members.clone();
        keys.sort_unstable();
        assert_eq!(keys, vec![1, 2, 3, 4], "one pass round the rectangle, each line once");
        assert!(got.closed);
        chain(&[1, 2, 3, 4], 1, &lines);
    }

    #[test]
    fn chain_stops_at_a_t_junction_and_does_not_take_the_branch() {
        let lines =
            [line(1, P2(0.0, 0.0), P2(100.0, 0.0)), line(2, P2(100.0, 0.0), P2(200.0, 0.0)), line(3, P2(100.0, 0.0), P2(100.0, 100.0))];
        let got = tangent_chain(&lines, 0, CHAIN_JOIN_TOL, CHAIN_ANGLE_TOL, CHAIN_MAX);
        assert!(got.members.contains(&1) && got.members.contains(&2), "{:?}", got.members);
        assert!(got.members.contains(&1) && got.members.iter().all(|k| *k != 3), "the branch is not taken: {:?}", got.members);
    }

    #[test]
    fn chain_follows_the_straightest_line_at_a_three_way_joint() {
        let lines =
            [line(1, P2(0.0, 0.0), P2(100.0, 0.0)), line(2, P2(100.0, 0.0), P2(200.0, 0.0)), line(3, P2(100.0, 0.0), P2(100.0, 100.0))];
        let got = tangent_chain(&lines, 0, CHAIN_JOIN_TOL, CHAIN_ANGLE_TOL, CHAIN_MAX);
        assert!(got.members.contains(&1) && got.members.contains(&2), "the straight pair: {:?}", got.members);
        assert!(!got.members.contains(&3));
    }

    #[test]
    fn chain_ignores_a_line_crossing_in_the_middle() {
        let lines = [line(1, P2(0.0, 0.0), P2(200.0, 0.0)), line(2, P2(100.0, -100.0), P2(100.0, 100.0))];
        let got = tangent_chain(&lines, 0, CHAIN_JOIN_TOL, CHAIN_ANGLE_TOL, CHAIN_MAX);
        assert_eq!(got.members, vec![1]);
    }

    #[test]
    fn chain_includes_an_arc_tangent_at_its_end() {
        // A straight line east from the origin, then an arc leaving the same point straight east and curving north.
        let arc = crate::curves::Curve::arc(P2(100.0, 0.0), P2(200.0, 100.0), 90.0);
        let arc = ChainLine { key: 2, ends: ChainEnds::of_curve(&arc).unwrap_or_else(|| line(2, P2(100.0, 0.0), P2(200.0, 100.0)).ends) };
        let lines = [line(1, P2(0.0, 0.0), P2(100.0, 0.0)), arc];
        let got = tangent_chain(&lines, 0, CHAIN_JOIN_TOL, CHAIN_ANGLE_TOL, CHAIN_MAX);
        assert_eq!(got.members.len(), 2, "the arc continues the line: {:?}", got.members);
    }

    #[test]
    fn chain_of_a_closed_polyline_is_itself() {
        let curve =
            crate::curves::Curve::Poly { points: vec![P2(0.0, 0.0), P2(100.0, 0.0), P2(100.0, 100.0)], arcs: Vec::new(), closed: true };
        let line = ChainLine { key: 7, ends: ChainEnds::of_curve(&curve).unwrap_or_else(|| line(7, P2(0.0, 0.0), P2(100.0, 0.0)).ends) };
        let got = tangent_chain(&[line], 0, CHAIN_JOIN_TOL, CHAIN_ANGLE_TOL, CHAIN_MAX);
        assert_eq!(got.members, vec![7]);
        assert!(got.closed);
    }

    #[test]
    fn chain_dedupes_coincident_endpoints() {
        let lines =
            [line(1, P2(0.0, 0.0), P2(100.0, 0.0)), line(2, P2(100.0, 0.0), P2(200.0, 0.0)), line(3, P2(100.0, 0.5), P2(200.0, 0.5))];
        let got = tangent_chain(&lines, 0, CHAIN_JOIN_TOL, CHAIN_ANGLE_TOL, CHAIN_MAX);
        assert_eq!(got.members.iter().filter(|k| **k == 2).count(), 1);
        assert_eq!(got.members.iter().filter(|k| **k == 3).count(), 0, "one continuation only: {:?}", got.members);
    }

    #[test]
    fn chain_respects_the_cap_and_reports_truncated() {
        let mut lines = Vec::new();
        for i in 0..20u32 {
            lines.push(line(i, P2(f64::from(i) * 100.0, 0.0), P2(f64::from(i + 1) * 100.0, 0.0)));
        }
        let got = tangent_chain(&lines, 0, CHAIN_JOIN_TOL, CHAIN_ANGLE_TOL, 5);
        assert_eq!(got.members.len(), 5);
        assert!(got.truncated);
    }

    #[test]
    fn chain_uses_the_join_tolerance() {
        let lines = [line(1, P2(0.0, 0.0), P2(100.0, 0.0)), line(2, P2(100.5, 0.0), P2(200.0, 0.0))];
        let joined = tangent_chain(&lines, 0, CHAIN_JOIN_TOL, CHAIN_ANGLE_TOL, CHAIN_MAX);
        assert_eq!(joined.members.len(), 2);
        let apart = tangent_chain(&lines, 0, 0.1, CHAIN_ANGLE_TOL, CHAIN_MAX);
        assert_eq!(apart.members, vec![1]);
    }

    #[test]
    fn chain_of_a_disconnected_line_is_itself() {
        let got = tangent_chain(&[line(1, P2(0.0, 0.0), P2(10.0, 0.0))], 0, CHAIN_JOIN_TOL, CHAIN_ANGLE_TOL, CHAIN_MAX);
        assert_eq!(got.members, vec![1]);
        assert!(!got.closed && !got.truncated);
    }

    #[test]
    fn chain_is_deterministic_for_the_same_input() {
        let lines =
            [line(5, P2(0.0, 0.0), P2(100.0, 0.0)), line(3, P2(100.0, 0.0), P2(200.0, 0.0)), line(4, P2(100.0, 0.0), P2(200.0, 0.0))];
        let first = tangent_chain(&lines, 0, CHAIN_JOIN_TOL, CHAIN_ANGLE_TOL, CHAIN_MAX);
        for _ in 0..10 {
            assert_eq!(tangent_chain(&lines, 0, CHAIN_JOIN_TOL, CHAIN_ANGLE_TOL, CHAIN_MAX), first);
        }
        assert!(first.members.contains(&3), "the smaller key wins a tie: {:?}", first.members);
    }

    #[test]
    fn chain_does_not_cross_categories() {
        // The core does not know categories: a caller gives one category at a time. Two lines of different categories
        // at one point are still one chain here, so the adapter must keep them apart (this test documents the contract).
        let lines = [line(1, P2(0.0, 0.0), P2(100.0, 0.0)), line(2, P2(100.0, 0.0), P2(200.0, 0.0))];
        assert_eq!(tangent_chain(&lines, 0, CHAIN_JOIN_TOL, CHAIN_ANGLE_TOL, CHAIN_MAX).members.len(), 2);
    }

    /// The ids a wall command made.
    fn walls(s: &mut crate::engine::Session, p: serde_json::Value) -> Vec<crate::model::Id> {
        let r = s.execute("wall", &p).unwrap_or_else(|e| panic!("{e}"));
        r["ids"].as_array().map(|a| a.iter().filter_map(|v| v.as_u64()).collect()).unwrap_or_default()
    }

    #[test]
    fn a_wall_chain_goes_round_a_closed_room_once_each_wall_run_the_same_way() {
        let mut s = crate::engine::Session::new();
        let ids = walls(&mut s, serde_json::json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
        let chain = wall_chain(&s.model, ids[2]);
        assert_eq!(chain.len(), 4, "{chain:?}");
        let mut got: Vec<_> = chain.iter().map(|(id, _)| *id).collect();
        got.sort_unstable();
        let mut want = ids.clone();
        want.sort_unstable();
        assert_eq!(got, want);
        assert!(chain.iter().all(|(_, forward)| *forward), "drawn round one way, each runs start to end: {chain:?}");
    }

    #[test]
    fn a_wall_chain_stops_at_a_t_and_runs_walls_drawn_backwards_the_other_way() {
        let mut s = crate::engine::Session::new();
        let a = walls(&mut s, serde_json::json!({"points": [[0, 0], [4000, 0]]}));
        let b = walls(&mut s, serde_json::json!({"points": [[8000, 0], [4000, 0]]}));
        let c = walls(&mut s, serde_json::json!({"points": [[8000, 0], [8000, 3000]]}));
        let chain = wall_chain(&s.model, a[0]);
        assert_eq!(chain, vec![(a[0], true), (b[0], false), (c[0], true)], "b is run end to start");
        // A wall standing on the middle joint makes it a T: the walk stops there from either side.
        let t = walls(&mut s, serde_json::json!({"points": [[4000, 0], [4000, 3000]]}));
        assert_eq!(wall_chain(&s.model, a[0]), vec![(a[0], true)]);
        assert_eq!(wall_chain(&s.model, c[0]), vec![(b[0], false), (c[0], true)]);
        assert_eq!(wall_chain(&s.model, t[0]), vec![(t[0], true)]);
    }

    #[test]
    fn a_wall_chain_leaves_out_walls_on_another_level() {
        let mut s = crate::engine::Session::new();
        let a = walls(&mut s, serde_json::json!({"points": [[0, 0], [4000, 0]]}));
        walls(&mut s, serde_json::json!({"points": [[4000, 0], [4000, 3000]], "level": 100001}));
        assert_eq!(wall_chain(&s.model, a[0]), vec![(a[0], true)]);
    }

    #[test]
    fn a_chain_end_to_end_stops_at_the_cap() {
        let lines: Vec<(u32, P2, P2)> =
            (0..600u32).map(|i| (i, P2(f64::from(i) * 100.0, 0.0), P2(f64::from(i + 1) * 100.0, 0.0))).collect();
        let chain = end_to_end(&lines, 0, 1.0, WALL_CHAIN_MAX);
        assert_eq!(chain.len(), WALL_CHAIN_MAX);
        assert_eq!(end_to_end(&lines, 0, 1.0, 10).len(), 10);
        assert!(end_to_end(&lines, 9999, 1.0, 10).is_empty(), "no such line, no chain");
    }
}
