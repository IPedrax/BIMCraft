//! How the ground runs across contours that say no heights ([the site](../../../../../docs/areas/site.md#ground-from-flat-contours)):
//! which side of each is uphill, and how many contours up or down each is from the others.
//!
//! Between two contours that face each other over bare ground the height differs by one interval or, over a ridge or through a
//! valley, by none. Lines are cast from every contour, both ways, to what it faces: the closer and the more alongside, the surer
//! the slope goes on from one to the other. The surest are believed first; what is left then says where ridges, valleys, tops
//! and passes are.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::geom::P2;
use crate::site::flat::join::{Grid, Joined};

/// The most lines cast.
const MAX_CAST: usize = 150_000;
/// The most links turned to see whether the main contours fit better.
const MAX_TURNED: usize = 400;
/// The most work turning them may take: contours placed, all together.
const MAX_PLACED: usize = 20_000_000;

/// A contour, and whether its left side or its right.
pub type Side = (usize, bool);

/// Two contours that face each other: from which side of each (left of the way it is drawn, or right), and how surely the slope
/// goes on across.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Facing {
    pub a: Side,
    pub b: Side,
    pub weight: f64,
    pub at: P2,
}

/// How the ground runs, up to turning it all upside down.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rise {
    /// Each contour's place in the order, counted in intervals from the first of its set.
    pub level: Vec<i64>,
    /// Whether uphill is to the left of the way it is drawn.
    pub left_up: Vec<bool>,
    /// Which contours are placed together: those that face each other, one after another.
    pub set: Vec<usize>,
    /// Where two contours' places do not fit how they face each other.
    pub torn: Vec<P2>,
}

/// The contours' segments, each with whose it is.
pub fn segments(contours: &[Joined]) -> Vec<(P2, P2, usize)> {
    contours
        .iter()
        .enumerate()
        .flat_map(|(k, c)| {
            let last = if c.closed { c.points.last().copied().zip(c.points.first().copied()) } else { None };
            c.points.windows(2).map(|w| (w[0], w[1])).chain(last).map(move |(a, b)| (a, b, k))
        })
        .collect()
}

/// What faces what.
pub fn facing(contours: &[Joined]) -> Vec<Facing> {
    let grid = Grid::new(segments(contours));
    let (mut lo, mut hi, mut total) = (P2(f64::MAX, f64::MAX), P2(f64::MIN, f64::MIN), 0.0);
    for (a, b, _) in &grid.segments {
        for p in [a, b] {
            (lo, hi) = (P2(lo.0.min(p.0), lo.1.min(p.1)), P2(hi.0.max(p.0), hi.1.max(p.1)));
        }
        total += a.dist(*b);
    }
    if total <= 0.0 {
        return Vec::new();
    }
    let far = lo.dist(hi);
    // One line cast every `step` along the contours, however long the segments are.
    let step = (total / MAX_CAST as f64).max(far / 1500.0);
    let mut found: BTreeMap<(Side, Side), (f64, f64, P2)> = BTreeMap::new();
    let (mut along, mut due) = (0.0, step * 0.5);
    for (i, &(a, b, k)) in grid.segments.iter().enumerate() {
        let (long, way) = (a.dist(b), (b - a).unit());
        while due < along + long {
            let p = a + way * (due - along);
            due += step;
            for left in [true, false] {
                let ray = if left { way.perp() } else { way.perp() * -1.0 };
                let Some((t, j)) = grid.first(p, p + ray * far, 0.0, |j| j == i) else { continue };
                let (c, d, m) = grid.segments[j];
                if m == k {
                    continue;
                }
                let other = (d - c).unit();
                // The side of the other contour the line comes to it from.
                let from_left = other.cross(ray) < 0.0;
                let alongside = other.cross(ray).powi(2);
                let gone = (t * far).max(1.0);
                let w = step * alongside / gone;
                let (x, y) = if k < m { ((k, left), (m, from_left)) } else { ((m, from_left), (k, left)) };
                let e = found.entry((x, y)).or_insert((0.0, f64::MAX, p));
                e.0 += w;
                if gone < e.1 {
                    (e.1, e.2) = (gone, p + ray * (gone * 0.5));
                }
            }
        }
        along += long;
    }
    found.into_iter().map(|((a, b), (weight, _, at))| Facing { a, b, weight, at }).collect()
}

/// A contour's points evenly along it, about a hundred, so how it bends shows and how it was drawn doesn't.
fn even(c: &Joined) -> Vec<P2> {
    let pts: Vec<P2> = c.points.iter().copied().chain(c.closed.then(|| c.points.first().copied()).flatten()).collect();
    let total: f64 = pts.windows(2).map(|w| w[0].dist(w[1])).sum();
    let step = (total / 100.0).max(1.0);
    let (mut out, mut along, mut due) = (Vec::new(), 0.0, 0.0);
    for w in pts.windows(2) {
        let long = w[0].dist(w[1]);
        while due < along + long {
            out.push(w[0] + (w[1] - w[0]) * ((due - along) / long));
            due += step;
        }
        along += long;
    }
    out
}

/// What is known of the contours beside what faces what.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Known {
    /// Heights known, counted in intervals.
    pub heights: Vec<Option<i64>>,
    /// Which are main contours, and every how many one is; none where the drawing doesn't tell them apart.
    pub major: Option<(Vec<bool>, i64)>,
}

/// The surest of what faces what, as a tree over the contours: whether the slope goes on across each.
struct Tree<'f> {
    links: Vec<(&'f Facing, bool)>,
    of: Vec<Vec<usize>>,
}

impl Tree<'_> {
    /// Each contour's place and side, from the links on.
    fn placed(&self) -> Rise {
        let n = self.of.len();
        let mut r = Rise { level: vec![0; n], left_up: vec![true; n], set: vec![usize::MAX; n], torn: Vec::new() };
        for first in 0..n {
            if r.set[first] != usize::MAX {
                continue;
            }
            r.set[first] = first;
            let mut next = VecDeque::from([first]);
            while let Some(k) = next.pop_front() {
                for &l in &self.of[k] {
                    let (f, on) = self.links[l];
                    let (from, to) = if f.a.0 == k { (f.a, f.b) } else { (f.b, f.a) };
                    if r.set[to.0] != usize::MAX {
                        continue;
                    }
                    r.set[to.0] = first;
                    // Where the slope goes on, the side that faces is uphill of one and downhill of the other.
                    let up = r.left_up[from.0] == from.1;
                    r.left_up[to.0] = (up != on) == to.1;
                    r.level[to.0] = r.ground(from) + i64::from(r.left_up[to.0] != to.1);
                    next.push_back(to.0);
                }
            }
        }
        r
    }
}

impl Rise {
    /// The ground on the `left` of contour `k` or the right of it, by the place of the contour under it.
    fn ground(&self, (k, left): Side) -> i64 {
        self.level[k] - i64::from(self.left_up[k] != left)
    }

    /// The same ground upside down.
    pub fn turn(&mut self) {
        self.level.iter_mut().for_each(|l| *l = -*l);
        self.left_up.iter_mut().for_each(|l| *l = !*l);
    }
}

/// How many main contours stand off the others, counted `every` so many.
fn off(r: &Rise, major: &[bool], every: i64) -> usize {
    let mut by: BTreeMap<(usize, i64), usize> = BTreeMap::new();
    let mut all: BTreeMap<usize, usize> = BTreeMap::new();
    for k in (0..major.len()).filter(|k| major[*k]) {
        *by.entry((r.set[k], r.level[k].rem_euclid(every))).or_default() += 1;
        *all.entry(r.set[k]).or_default() += 1;
    }
    all.iter().map(|(set, n)| n - by.iter().filter(|((s, _), _)| s == set).map(|(_, n)| *n).max().unwrap_or(0)).sum()
}

/// The order of the contours, by what faces what and what is known.
pub fn rise(contours: usize, facing: &[Facing], known: &Known) -> Rise {
    let height = |k: usize| known.heights.get(k).copied().flatten();
    // Two of known heights a step apart or none say themselves whether the slope goes on between them, before all others; more
    // than a step apart, one is wrong or a contour is missing, and they say nothing.
    let known_apart = |f: &Facing| Some(height(f.a.0)?.saturating_sub(height(f.b.0)?).saturating_abs()).filter(|d| *d <= 1);
    let mut order: Vec<(bool, &Facing, bool)> = facing
        .iter()
        .map(|f| match known_apart(f) {
            Some(apart) => (true, f, apart == 1),
            None => (false, f, true),
        })
        .collect();
    order.sort_by(|x, y| y.0.cmp(&x.0).then(y.1.weight.total_cmp(&x.1.weight)).then((x.1.a, x.1.b).cmp(&(y.1.a, y.1.b))));
    let mut root: Vec<usize> = (0..contours).collect();
    let mut tree = Tree { links: Vec::new(), of: vec![Vec::new(); contours] };
    for (_, f, on) in &order {
        let (a, b) = (first(&mut root, f.a.0), first(&mut root, f.b.0));
        if a != b {
            root[a.max(b)] = a.min(b);
            tree.of[f.a.0].push(tree.links.len());
            tree.of[f.b.0].push(tree.links.len());
            tree.links.push((f, *on));
        }
    }
    let mut r = tree.placed();
    // Main contours that stand off the others: a ridge or a valley was taken for a slope, where the drawing is least sure.
    if let Some((major, every)) = &known.major {
        let mut wrong = off(&r, major, *every);
        let mut weakest: Vec<usize> = (0..tree.links.len()).collect();
        weakest.sort_by(|a, b| tree.links[*a].0.weight.total_cmp(&tree.links[*b].0.weight));
        let mut tries = MAX_PLACED / contours.max(1);
        while wrong > 0 {
            let better = weakest.iter().take(MAX_TURNED).find_map(|&l| {
                let (f, _) = tree.links[l];
                if known_apart(f).is_some() {
                    return None;
                }
                tries = tries.checked_sub(1)?;
                tree.links[l].1 ^= true;
                let now = tree.placed();
                let left = off(&now, major, *every);
                if left < wrong {
                    return Some((now, left));
                }
                tree.links[l].1 ^= true;
                None
            });
            let Some((now, left)) = better else { break };
            (r, wrong) = (now, left);
        }
    }
    r.torn = order.iter().filter(|(_, f, _)| r.ground(f.a) != r.ground(f.b)).map(|(_, f, _)| f.at).collect();
    r
}

/// The first of those `i` is tied to.
fn first(root: &mut [usize], mut i: usize) -> usize {
    while root[i] != i {
        root[i] = root[root[i]];
        i = root[i];
    }
    i
}

/// Whether the ground is likelier as `r` has it (over 0) than upside down: water cuts valleys sharper than ridges, so contours
/// bend sharpest where they point uphill, and closed ones stand round tops more often than round hollows.
pub fn upright(contours: &[Joined], r: &Rise, facing: &[Facing]) -> f64 {
    let sides: BTreeSet<Side> = facing.iter().flat_map(|f| [f.a, f.b]).collect();
    let (mut bends, mut all, mut tops, mut ends) = (0.0, 0.0, 0.0, 0.0);
    for (k, c) in contours.iter().enumerate() {
        let up = |left: bool| if r.left_up[k] == left { 1.0 } else { -1.0 };
        if c.closed {
            // One with nothing in it is a top or a bottom.
            let left_in = crate::geom::area(&c.points) > 0.0;
            if !sides.contains(&(k, left_in)) {
                (tops, ends) = (tops + up(left_in), ends + 1.0);
            }
        }
        let pts = even(c);
        let n = pts.len();
        for i in 0..if c.closed { n } else { n.saturating_sub(2) } {
            let [a, b, d] = [i, i + 1, i + 2].map(|j| pts[j % n]);
            let (u, v) = ((b - a).unit(), (d - b).unit());
            let turn = u.cross(v).atan2(u.dot(v));
            // Turning left, it points to its right.
            let sharp = turn.abs().powi(3);
            (bends, all) = (bends + up(turn < 0.0) * sharp, all + sharp);
        }
    }
    let share = |part: f64, all: f64| if all > 1e-9 { part / all } else { 0.0 };
    share(bends, all) + share(tops, ends) * 0.5
}
