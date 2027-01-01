//! The hole a door or a window makes in its wall, measured in what the wall's own graphics draw.
//!
//! An instance's record box holds all its family draws: the frame, and with it a trim round the frame, shutters folded back on the
//! wall, a canopy. So the box is the most the hole can be, and the wall's solid, which Revit has already cut, says what it is. From
//! the middle of the box, lines along the wall and upright run to the first faces of the wall they meet, at several depths of its
//! thickness: what they leave clear is the hole. Plain geometry on the triangles [`crate::generic::wall_cut`] reads.

use std::collections::BTreeMap;

use bimcraft_core::geom::P2;

type Triangle = [[f64; 3]; 3];

/// A hole in a wall: from and to along the wall, millimetres from its start, and its bottom and top, in the project's heights.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Hole {
    pub span: (f64, f64),
    pub rise: (f64, f64),
}

/// The depths of the wall's thickness the hole is measured at: odd fractions, so a line seldom runs in a face between layers.
const DEPTHS: [f64; 5] = [0.083, 0.291, 0.513, 0.707, 0.919];
/// The heights of the box the hole is looked for at, the middle first: a box that runs far up (a family's sun shade, what it cuts) has
/// its middle over the hole.
const HEIGHTS: [f64; 7] = [0.5, 0.25, 0.75, 0.375, 0.125, 0.625, 0.875];
/// Two faces nearer than this (mm) along a line are one: a wall's layers and its whole draw the same jamb.
const SAME: f64 = 0.05;
/// How many times the two lines are run, each from the middle of what the other left: a round hole takes two.
const ROUNDS: usize = 6;
/// The least a hole measures either way, mm: less is a crack between two parts of the wall.
const LEAST: f64 = 10.0;
/// The most triangles the holes of one import are measured in, each wall's counted again for each opening in it: a file made to hold
/// thousands of openings in a wall of a great many faces is not worked on without end. Past it, an opening keeps its box. The houses
/// and samples read take a few tens of thousands.
pub(crate) const MOST_WORK: usize = 10_000_000;

/// The hole the wall from `start` to `end`, drawn as `drawn` (the project's axes, mm), has inside `most`, the box of the door or
/// window in it: never larger than `most`. None where the wall is solid in the middle of the box, or has no such hole.
/// Takes the wall's triangles off `work` ([`MOST_WORK`] for an import), and none where too little is left.
pub(crate) fn hole(drawn: &[Triangle], start: P2, end: P2, most: Hole, work: &mut usize) -> Option<Hole> {
    *work = work.checked_sub(drawn.len())?;
    let long = start.dist(end);
    if long <= 0.0 {
        return None;
    }
    let (x, y) = ((end.0 - start.0) / long, (end.1 - start.1) / long);
    // Along the wall, up, and across it.
    let wall: Vec<Triangle> = drawn
        .iter()
        .map(|t| {
            t.map(|p| {
                let d = (p[0] - start.0, p[1] - start.1);
                [d.0 * x + d.1 * y, p[2], d.1 * x - d.0 * y]
            })
        })
        .collect();
    let near = |t: &&Triangle| {
        let over = |k: usize, (lo, hi): (f64, f64)| t.iter().any(|p| p[k] >= lo) && t.iter().any(|p| p[k] <= hi);
        over(0, most.span) && over(1, most.rise)
    };
    let (front, back) =
        wall.iter().filter(near).flatten().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p[2]), hi.max(p[2])));
    if front >= back {
        return None;
    }
    clear_in(&wall, (front, back), most).or_else(|| {
        let cut = without_blocks(&wall, (front, back), most);
        let hole = (cut.len() < wall.len()).then(|| clear_in(&cut, (front, back), most)).flatten()?;
        // What is left has to close the hole at both jambs: with its block gone, a wall that draws no hole is clear right across the box.
        (hole.span.0 > most.span.0 && hole.span.1 < most.span.1).then_some(hole)
    })
}

/// The hole `wall` (in its own axes) leaves clear inside `most` between its faces `front` and `back`.
fn clear_in(wall: &[Triangle], (front, back): (f64, f64), most: Hole) -> Option<Hole> {
    HEIGHTS.iter().find_map(|h| {
        let from = most.rise.0 + (most.rise.1 - most.rise.0) * h;
        let found: Vec<Hole> = DEPTHS.iter().filter_map(|d| at_depth(wall, front + (back - front) * d, from, most)).collect();
        // A niche is clear at some depths only.
        if found.len() <= DEPTHS.len() / 2 {
            return None;
        }
        let all = found.into_iter().reduce(|a, b| Hole {
            span: (a.span.0.max(b.span.0), a.span.1.min(b.span.1)),
            rise: (a.rise.0.max(b.rise.0), a.rise.1.min(b.rise.1)),
        })?;
        let large = all.span.1 - all.span.0 >= LEAST && all.rise.1 - all.rise.0 >= LEAST;
        // Found away from the middle of the box, it is this opening's only where it is closed in the box: one that runs on past it may be
        // a neighbour's.
        let closed = all.span.0 > most.span.0 && all.span.1 < most.span.1 && all.rise.1 < most.rise.1;
        (large && (*h == HEIGHTS[0] || closed)).then_some(all)
    })
}

/// `wall` without the plain blocks as thick as it is that stand over all of `most`, their two long faces drawn or not: a wall attached
/// to a roof draws, with the solid it is, the edges of the block it was before it was cut.
fn without_blocks(wall: &[Triangle], (front, back): (f64, f64), most: Hole) -> Vec<Triangle> {
    let mut left = Vec::new();
    for body in bodies(wall) {
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for p in body.iter().flatten() {
            for k in 0..3 {
                (lo[k], hi[k]) = (lo[k].min(p[k]), hi[k].max(p[k]));
            }
        }
        let over = |k: usize, (a, b): (f64, f64)| lo[k] <= a + 1.0 && b - 1.0 <= hi[k];
        let plain = body.iter().flatten().all(|p| (0..3).all(|k| p[k] - lo[k] < SAME || hi[k] - p[k] < SAME));
        let thick = lo[2] - front < SAME && back - hi[2] < SAME;
        if !(plain && thick && over(0, most.span) && over(1, most.rise)) {
            left.extend(body);
        }
    }
    left
}

/// The triangles that hang together by their corners, body by body.
fn bodies(wall: &[Triangle]) -> Vec<Vec<Triangle>> {
    fn root(up: &mut [usize], mut i: usize) -> usize {
        while let Some(&next) = up.get(i)
            && next != i
        {
            let over = up.get(next).copied().unwrap_or(next);
            if let Some(slot) = up.get_mut(i) {
                *slot = over;
            }
            i = next;
        }
        i
    }
    let mut up: Vec<usize> = (0..wall.len()).collect();
    let mut first: BTreeMap<[i64; 3], usize> = BTreeMap::new();
    for (i, p) in wall.iter().enumerate().flat_map(|(i, t)| t.iter().map(move |p| (i, p))) {
        let with = *first.entry(p.map(|v| (v / SAME).round() as i64)).or_insert(i);
        let (a, b) = (root(&mut up, i), root(&mut up, with));
        if let Some(slot) = up.get_mut(a) {
            *slot = b;
        }
    }
    let mut out: BTreeMap<usize, Vec<Triangle>> = BTreeMap::new();
    for (i, t) in wall.iter().enumerate() {
        out.entry(root(&mut up, i)).or_default().push(*t);
    }
    out.into_values().collect()
}

/// The hole at one depth of the wall.
fn at_depth(wall: &[Triangle], depth: f64, from: f64, most: Hole) -> Option<Hole> {
    let middle = |(a, b): (f64, f64)| (a + b) / 2.0;
    let mut hole = most;
    let mut up = from;
    for _ in 0..ROUNDS {
        let was = hole;
        hole.span = clear(wall, 0, [middle(hole.span), up, depth], most.span)?;
        hole.rise = clear(wall, 1, [middle(hole.span), up, depth], most.rise)?;
        up = middle(hole.rise);
        if hole == was {
            break;
        }
    }
    Some(hole)
}

/// How far the line through `p` along axis `k` runs clear of the wall each way, within `most`; none where `p` is in the wall.
fn clear(wall: &[Triangle], k: usize, p: [f64; 3], most: (f64, f64)) -> Option<(f64, f64)> {
    let (u, v) = ((k + 1) % 3, (k + 2) % 3);
    let mut met: Vec<f64> = wall.iter().filter_map(|t| meets(t, (k, u, v), (p[u], p[v]))).collect();
    met.sort_by(f64::total_cmp);
    met.dedup_by(|a, b| (*a - *b).abs() < SAME);
    // A line leaves a solid as often as it enters it: an odd count of faces past the point says the point is in one.
    let past = met.partition_point(|m| *m <= p[k]);
    if (met.len() - past) % 2 == 1 {
        return None;
    }
    let before = past.checked_sub(1).and_then(|i| met.get(i)).copied();
    Some((before.map_or(most.0, |m| m.max(most.0)), met.get(past).map_or(most.1, |m| m.min(most.1))))
}

/// Where the line along axis `k` at (`a`, `b`) on the other two meets triangle `t`, its edges held to be in it.
fn meets(t: &Triangle, (k, u, v): (usize, usize, usize), (a, b): (f64, f64)) -> Option<f64> {
    let side = |p: &[f64; 3], q: &[f64; 3]| (p[u] - a) * (q[v] - b) - (q[u] - a) * (p[v] - b);
    let w = [side(&t[1], &t[2]), side(&t[2], &t[0]), side(&t[0], &t[1])];
    let all = w[0] + w[1] + w[2];
    // Seen edge on, it is met by no line or by a line's length.
    if all.abs() < 1e-6 || !(w.iter().all(|s| *s >= 0.0) || w.iter().all(|s| *s <= 0.0)) {
        return None;
    }
    let at = (w[0] * t[0][k] + w[1] * t[1][k] + w[2] * t[2][k]) / all;
    at.is_finite().then_some(at)
}
