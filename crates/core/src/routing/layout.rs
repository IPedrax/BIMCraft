//! Generate Layout's solutions (R-8): ways to join components' connectors (and a source) at 90°, as Revit offers them, each
//! a list of polylines that `generate_layout` builds as runs (its first the main), the solver fitting the bends and the
//! branches. `network`: a main along a line through the box round the connectors, each connector joined straight across to
//! it; `perimeter`: three or four sides of that box, pulled in; `intersections`: lines out from each connector, joined
//! where they cross. Obstacles are `avoid`'s, a tree grown one connector at a time by `astar` (in `commands::route`).

use crate::view3d::P3;

/// The most solutions of each kind: Revit's numbers.
pub const MOST_NETWORK: usize = 6;
pub const MOST_PERIMETER: usize = 5;
pub const MOST_INTERSECTIONS: usize = 8;

/// A solution: its polylines, the first its main where it has one.
#[derive(Clone, Debug, PartialEq)]
pub struct Solution {
    pub segments: Vec<Vec<P3>>,
}

impl Solution {
    pub fn length(&self) -> f64 {
        self.segments.iter().flat_map(|l| l.windows(2)).map(|w| crate::routing::fitting::dist(w[0], w[1])).sum()
    }

    pub fn bends(&self) -> usize {
        self.segments.iter().map(|l| l.len().saturating_sub(2)).sum()
    }
}

/// `p` with its legs of no length and its corners that don't turn left out.
fn tidy(p: Vec<P3>) -> Vec<P3> {
    let mut out: Vec<P3> = Vec::new();
    for q in p {
        if out.last().is_some_and(|l| crate::routing::fitting::dist(*l, q) < 1e-6) {
            continue;
        }
        out.push(q);
    }
    let mut k = 1;
    while k + 1 < out.len() {
        let a = crate::view3d::unit(crate::view3d::sub(out[k], out[k - 1]));
        let b = crate::view3d::unit(crate::view3d::sub(out[k + 1], out[k]));
        if crate::view3d::dot(a, b) > 1.0 - 1e-9 {
            out.remove(k);
        } else {
            k += 1;
        }
    }
    out
}

fn push_unique(out: &mut Vec<Solution>, s: Solution) {
    let s = Solution { segments: s.segments.into_iter().map(tidy).filter(|l| l.len() >= 2).collect() };
    if s.segments.is_empty() {
        return;
    }
    let same = |a: &Solution| {
        a.segments.len() == s.segments.len()
            && a.segments
                .iter()
                .zip(&s.segments)
                .all(|(x, y)| x.len() == y.len() && x.iter().zip(y).all(|(p, q)| crate::routing::fitting::dist(*p, *q) < 1e-6))
    };
    if !out.iter().any(same) {
        out.push(s);
    }
}

/// The box round `pts` in plan: low and high corner.
fn plan_box(pts: &[P3]) -> ([f64; 2], [f64; 2]) {
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for p in pts {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (lo, hi)
}

/// A branch from `t` down (or up) to height `z`, then straight across onto the main, which runs along axis `along` (0: x,
/// 1: y) where the other plan coordinate is `at`.
fn branch_to_main(t: P3, z: f64, along: usize, at: f64) -> Vec<P3> {
    let across = 1 - along;
    let mut down = t;
    down[2] = z;
    let mut foot = down;
    foot[across] = at;
    vec![t, down, foot]
}

/// The network solutions: a main along x or along y, through the box's middle line or a quarter either side, each
/// terminal (and the source `to`) joined to it at 90°, at height `z`.
pub fn network(terms: &[P3], to: Option<P3>, z: f64, offset: f64) -> Vec<Solution> {
    let mut all: Vec<P3> = terms.to_vec();
    all.extend(to);
    let (lo, hi) = plan_box(&all);
    let long = if hi[0] - lo[0] >= hi[1] - lo[1] { 0 } else { 1 };
    let mut out = Vec::new();
    for along in [long, 1 - long] {
        let across = 1 - along;
        let span = hi[across] - lo[across];
        let mid = (lo[across] + hi[across]) / 2.0;
        let step = (span / 4.0).max(offset);
        for at in [mid, mid - step, mid + step] {
            let branches: Vec<Vec<P3>> = all.iter().map(|t| branch_to_main(*t, z, along, at)).collect();
            let feet: Vec<f64> = branches.iter().filter_map(|b| b.last().map(|p| p[along])).collect();
            let (a, b) = feet.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(*v), b.max(*v)));
            if !(a.is_finite() && b.is_finite()) || b - a < 1.0 {
                continue;
            }
            // The main, broken where a terminal stands on it (a branch of no length), so it stands at a joint.
            let mut cuts: Vec<f64> = vec![a, b];
            for br in &branches {
                if br.windows(2).all(|w| crate::routing::fitting::dist(w[0], w[1]) < 1e-6) {
                    cuts.push(br[0][along]);
                }
            }
            cuts.sort_by(f64::total_cmp);
            cuts.dedup_by(|x, y| (*x - *y).abs() < 1e-6);
            let point = |v: f64| {
                let mut p = [0.0; 3];
                p[along] = v;
                p[across] = at;
                p[2] = z;
                p
            };
            let mut segments: Vec<Vec<P3>> = cuts.windows(2).map(|w| vec![point(w[0]), point(w[1])]).collect();
            segments.extend(branches);
            push_unique(&mut out, Solution { segments });
            if out.len() >= MOST_NETWORK {
                return out;
            }
        }
    }
    out
}

/// The perimeter solutions: the box round the terminals pulled in by `inset` (pushed out where it is narrower than two
/// insets), as a loop of four sides and as each three, each terminal joined to its nearest side.
pub fn perimeter(terms: &[P3], to: Option<P3>, z: f64, inset: f64) -> Vec<Solution> {
    let mut all: Vec<P3> = terms.to_vec();
    all.extend(to);
    let (mut lo, mut hi) = plan_box(&all);
    for k in 0..2 {
        if hi[k] - lo[k] > 2.0 * inset {
            lo[k] += inset;
            hi[k] -= inset;
        } else {
            lo[k] -= inset;
            hi[k] += inset;
        }
    }
    let c = [[lo[0], lo[1], z], [hi[0], lo[1], z], [hi[0], hi[1], z], [lo[0], hi[1], z]];
    // The sides, each from corner k to corner k + 1.
    let mut out = Vec::new();
    for omit in [None, Some(0usize), Some(1), Some(2), Some(3)] {
        let sides: Vec<usize> = (0..4).filter(|k| Some(*k) != omit).collect();
        // The main: the sides kept, in order round the box, starting after the one left out.
        let main: Vec<P3> = match omit {
            None => vec![c[0], c[1], c[2], c[3], c[0]],
            Some(o) => (1..=4).map(|j| c[(o + j) % 4]).collect(),
        };
        let mut segments = vec![main];
        for t in &all {
            let mut down = *t;
            down[2] = z;
            // The nearest point of the sides kept, reached across.
            let best = sides
                .iter()
                .map(|&k| {
                    let (a, b) = (c[k], c[(k + 1) % 4]);
                    let foot = crate::routing::astar::nearest_on(a, b, down);
                    (crate::routing::fitting::dist(foot, down), foot)
                })
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((_, foot)) = best {
                // Across at 90° where the foot is square to it; else along one axis then the other.
                let mut corner = down;
                if (foot[0] - down[0]).abs() > 1e-6 && (foot[1] - down[1]).abs() > 1e-6 {
                    corner[0] = foot[0];
                }
                segments.push(vec![*t, down, corner, foot]);
            }
        }
        push_unique(&mut out, Solution { segments });
    }
    out.truncate(MOST_PERIMETER);
    out
}

/// The intersection solutions: the terminals in order (by x or by y, either way), each joined to the next where a line out
/// of it along one axis crosses a line out of the next along the other, at height `z`; each terminal dropped (or raised)
/// to that height where it stands.
pub fn intersections(terms: &[P3], to: Option<P3>, z: f64) -> Vec<Solution> {
    let mut out = Vec::new();
    for key in [0usize, 1] {
        for first in [0usize, 1] {
            for reverse in [false, true] {
                let mut order: Vec<P3> = terms.to_vec();
                order.sort_by(|a, b| a[key].total_cmp(&b[key]).then(a[1 - key].total_cmp(&b[1 - key])));
                if reverse {
                    order.reverse();
                }
                order.extend(to);
                let at = |t: P3| [t[0], t[1], z];
                // A polyline from each terminal to the next, so each stands at a joint, never on a run's side.
                let mut segments: Vec<Vec<P3>> = order
                    .windows(2)
                    .map(|w| {
                        let (a, b) = (at(w[0]), at(w[1]));
                        // Out of the first along axis `first`, into the next along the other.
                        let mut corner = a;
                        corner[first] = b[first];
                        vec![a, corner, b]
                    })
                    .collect();
                for t in &order {
                    if (t[2] - z).abs() > 1e-6 {
                        segments.push(vec![*t, at(*t)]);
                    }
                }
                push_unique(&mut out, Solution { segments });
            }
        }
    }
    out.truncate(MOST_INTERSECTIONS);
    out
}
