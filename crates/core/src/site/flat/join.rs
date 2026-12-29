//! Which pieces of a drawing are one contour ([the site](../../../../../docs/areas/site.md#ground-from-flat-contours)): a survey
//! breaks a contour where its height is written, and programs write one in pieces. Pieces that touch are one; across a gap, two
//! ends are joined by a straight segment where they run on towards each other, nothing lies between them but the height
//! written there, and no other pair of ends is a better one.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::geom::P2;

/// Ends of two pieces within this of each other are one place, mm.
pub const TOUCH: f64 = 10.0;
/// How little two ends may run on towards each other and still be joined: the two cosines, off the way across, together.
const AHEAD: f64 = -0.4;
/// How far across the drawing a gap is looked across, of its diagonal; the widest bridged is this many times the usual one.
const REACH: f64 = 0.06;
const WIDEST: f64 = 2.5;
/// What leaving an end loose costs, in usual gaps: at the survey's edge and inside it.
const AT_EDGE: f64 = 0.6;
const INSIDE: f64 = 3.0;
/// The most times the pairs are gone over.
const PASSES: usize = 20;
/// The most kinds of gap a drawing is looked over for.
const KINDS: usize = 3;
/// The most candidates an end is compared with.
const MAX_NEAR: usize = 24;

/// A line of a contour, as the drawing has it or joined of several: its points, whether it closes, its layer's number, and the
/// segments that join what it is made of.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Joined {
    pub points: Vec<P2>,
    pub closed: bool,
    pub layer: usize,
    pub bridges: Vec<[P2; 2]>,
}

/// The box round points, its low corner and its high one.
pub fn box_of(points: impl Iterator<Item = P2>) -> (P2, P2) {
    points.fold((P2(f64::MAX, f64::MAX), P2(f64::MIN, f64::MIN)), |(lo, hi), p| {
        (P2(lo.0.min(p.0), lo.1.min(p.1)), P2(hi.0.max(p.0), hi.1.max(p.1)))
    })
}

/// Segments by square, so each looks only at those near it.
pub struct Grid {
    lo: P2,
    cell: f64,
    size: (i64, i64),
    cells: HashMap<(i64, i64), Vec<u32>>,
    /// Each segment and whose it is.
    pub segments: Vec<(P2, P2, usize)>,
}

impl Grid {
    pub fn new(segments: Vec<(P2, P2, usize)>) -> Grid {
        let (lo, hi) = box_of(segments.iter().flat_map(|s| [s.0, s.1]));
        let (lo, hi) = if segments.is_empty() { (P2(0.0, 0.0), P2(0.0, 0.0)) } else { (lo, hi) };
        // About as many squares as segments, and never so many along a side that a long segment fills the memory.
        let across = (hi.0 - lo.0).max(hi.1 - lo.1).max(1.0);
        let cell = across / (segments.len() as f64).sqrt().clamp(1.0, 1000.0);
        let size = (((hi.0 - lo.0) / cell) as i64, ((hi.1 - lo.1) / cell) as i64);
        let mut g = Grid { lo, cell, size, cells: HashMap::new(), segments: Vec::new() };
        for (i, (a, b, _)) in segments.iter().enumerate() {
            g.walk(*a, *b, |at, cells| {
                cells.entry(at).or_default().push(i as u32);
                false
            });
        }
        g.segments = segments;
        g
    }

    /// The diagonal of all it holds, mm.
    pub fn across(&self) -> f64 {
        P2(self.size.0 as f64 + 1.0, self.size.1 as f64 + 1.0).length() * self.cell
    }

    /// The segments within `reach` of `p`: how far, and whose.
    pub fn near(&self, p: P2, reach: f64) -> Vec<(f64, usize)> {
        let ((x0, y0), (x1, y1)) = (self.square(p - P2(reach, reach)), self.square(p + P2(reach, reach)));
        let (xs, ys) = (x0.max(0)..=x1.min(self.size.0 + 1), y0.max(0)..=y1.min(self.size.1 + 1));
        let mut found: Vec<u32> =
            xs.flat_map(|x| ys.clone().map(move |y| (x, y))).filter_map(|c| self.cells.get(&c)).flatten().copied().collect();
        found.sort_unstable();
        found.dedup();
        let far = |i: u32| self.segments.get(i as usize).map(|(a, b, k)| (crate::geom::dist_to_segment(p, *a, *b), *k));
        found.into_iter().filter_map(far).filter(|(d, _)| *d <= reach).collect()
    }

    fn square(&self, p: P2) -> (i64, i64) {
        (((p.0 - self.lo.0) / self.cell).floor() as i64, ((p.1 - self.lo.1) / self.cell).floor() as i64)
    }

    /// The squares from `a` to `b` in order, until `f` says to stop.
    fn walk(&mut self, a: P2, b: P2, mut f: impl FnMut((i64, i64), &mut HashMap<(i64, i64), Vec<u32>>) -> bool) {
        let mut cells = std::mem::take(&mut self.cells);
        self.squares(a, b, |at| f(at, &mut cells));
        self.cells = cells;
    }

    fn squares(&self, a: P2, b: P2, mut f: impl FnMut((i64, i64)) -> bool) {
        let ((mut x, mut y), end) = (self.square(a), self.square(b));
        let d = b - a;
        let step = |v: f64| if v > 0.0 { 1 } else { -1 };
        let next = |v: f64, d: f64, lo: f64, at: i64| {
            if d == 0.0 { f64::INFINITY } else { (lo + (at + i64::from(d > 0.0)) as f64 * self.cell - v) / d }
        };
        let (mut tx, mut ty) = (next(a.0, d.0, self.lo.0, x), next(a.1, d.1, self.lo.1, y));
        let most = (end.0 - x).abs() + (end.1 - y).abs() + 2;
        for _ in 0..=most {
            if f((x, y)) || (x, y) == end {
                return;
            }
            if tx <= ty {
                x += step(d.0);
                tx = next(a.0, d.0, self.lo.0, x);
            } else {
                y += step(d.1);
                ty = next(a.1, d.1, self.lo.1, y);
            }
        }
    }

    /// The first segment that a line from `a` to `b` meets past `from` (0 to 1 along it): how far along, and which.
    pub fn first(&self, a: P2, b: P2, from: f64, skip: impl Fn(usize) -> bool) -> Option<(f64, usize)> {
        let (d, mut best) = (b - a, None::<(f64, usize)>);
        let length = d.length().max(1e-9);
        self.squares(a, b, |at| {
            if at.0 < -1 || at.1 < -1 || at.0 > self.size.0 + 1 || at.1 > self.size.1 + 1 {
                return true;
            }
            for &i in self.cells.get(&at).into_iter().flatten() {
                let (c, e, _) = self.segments[i as usize];
                if skip(i as usize) {
                    continue;
                }
                let v = e - c;
                let turn = d.cross(v);
                let (t, u) = if turn.abs() > 1e-9 * length * v.length() {
                    ((c - a).cross(v) / turn, (c - a).cross(d) / turn)
                } else if (c - a).cross(d).abs() <= length {
                    // Along the line itself, a millimetre off it at most: met at its nearer end.
                    let along = |p: P2| (p - a).dot(d) / (length * length);
                    (along(c).min(along(e)), 0.0)
                } else {
                    continue;
                };
                if t > from && t <= 1.0 && (0.0..=1.0).contains(&u) && best.is_none_or(|(s, _)| t < s) {
                    best = Some((t, i as usize));
                }
            }
            // What was met may lie in a square further on; it is the first once the walk has come as far.
            best.is_some_and(|(t, _)| {
                let q = a + d * t;
                let s = self.square(q);
                s == at || (q.dist(a) + self.cell * 2.0) / length < self.reached(a, d, at)
            })
        });
        best
    }

    /// How far along `d` from `a` square `at` begins.
    fn reached(&self, a: P2, d: P2, at: (i64, i64)) -> f64 {
        let mid = self.lo + P2(at.0 as f64 + 0.5, at.1 as f64 + 0.5) * self.cell;
        (mid - a).dot(d) / d.dot(d).max(1e-9) - self.cell / d.length().max(1e-9)
    }
}

/// An open piece's end: which piece, and whether its last point.
#[derive(Clone, Copy, Debug, PartialEq)]
struct End {
    piece: usize,
    last: bool,
    at: P2,
}

/// The way out of `piece` at its end, by where it was `back` mm before.
fn out(piece: &Joined, last: bool, back: f64) -> P2 {
    let walk = |pts: &mut dyn Iterator<Item = &P2>| {
        let Some(&end) = pts.next() else { return P2(0.0, 0.0) };
        let mut far = end;
        for &p in pts {
            far = p;
            if p.dist(end) >= back {
                break;
            }
        }
        (end - far).unit()
    };
    if last { walk(&mut piece.points.iter().rev()) } else { walk(&mut piece.points.iter()) }
}

fn length(p: &[P2]) -> f64 {
    p.windows(2).map(|w| w[0].dist(w[1])).sum()
}

/// Two ends that may be one contour's, by what joining them costs.
struct Pair {
    ends: (usize, usize),
    cost: f64,
    long: f64,
}

/// Places by square, about one to each, so the nearest are found without looking at the rest.
struct Spots {
    cell: f64,
    lo: P2,
    /// The furthest square from the first.
    size: i64,
    cells: HashMap<(i64, i64), Vec<(P2, usize)>>,
}

impl Spots {
    fn new(places: impl Iterator<Item = (P2, usize)>) -> Spots {
        let places: Vec<(P2, usize)> = places.collect();
        let (lo, hi) = if places.is_empty() { Default::default() } else { box_of(places.iter().map(|p| p.0)) };
        let across = (hi.0 - lo.0).max(hi.1 - lo.1).max(1.0);
        let cell = across / (places.len() as f64).sqrt().clamp(1.0, 2000.0);
        let mut s = Spots { cell, lo, size: (across / cell) as i64 + 1, cells: HashMap::new() };
        for p in places {
            s.cells.entry(s.square(p.0)).or_default().push(p);
        }
        s
    }

    fn square(&self, p: P2) -> (i64, i64) {
        (((p.0 - self.lo.0) / self.cell).floor() as i64, ((p.1 - self.lo.1) / self.cell).floor() as i64)
    }

    /// The `most` nearest `p` within `reach`, nearest first: how far, and which.
    fn near(&self, p: P2, reach: f64, most: usize) -> Vec<(f64, usize)> {
        let (x, y) = self.square(p);
        let mut out: Vec<(f64, usize)> = Vec::new();
        for ring in 0..=((reach / self.cell).ceil() as i64).min(self.size + 1) {
            // All nearer than this ring's squares are found.
            if out.iter().filter(|(d, _)| *d <= (ring - 1) as f64 * self.cell).count() >= most {
                break;
            }
            let side = |dx: i64| if dx.abs() == ring { (-ring..=ring).step_by(1) } else { (-ring..=ring).step_by(2 * ring as usize) };
            for at in (-ring..=ring).flat_map(|dx| side(dx).map(move |dy| (x + dx, y + dy))) {
                let here = self.cells.get(&at).into_iter().flatten().map(|(q, i)| (q.dist(p), *i));
                out.extend(here.filter(|(d, _)| *d <= reach));
            }
        }
        out.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        out.truncate(most);
        out
    }
}

/// The ends within `reach` of each end that is `free`, nearest first.
fn near(ends: &[End], free: &[bool], reach: f64) -> Vec<Vec<usize>> {
    let spots = Spots::new(ends.iter().zip(free).enumerate().filter(|(_, (_, free))| **free).map(|(i, (e, _))| (e.at, i)));
    let of = |(i, (e, free)): (usize, (&End, &bool))| {
        if !free {
            return Vec::new();
        }
        // One more than are wanted: itself.
        spots.near(e.at, reach, MAX_NEAR + 1).into_iter().map(|(_, j)| j).filter(|j| *j != i).collect()
    };
    ends.iter().zip(free).enumerate().map(of).collect()
}

/// Whether segments a-b and c-d cross inside both.
fn cross(a: P2, b: P2, c: P2, d: P2) -> bool {
    let side = |p: P2, q: P2, r: P2| (q - p).cross(r - p);
    side(c, d, a) * side(c, d, b) < 0.0 && side(a, b, c) * side(a, b, d) < 0.0
}

/// The contours `pieces` make. `written` is where heights are written; `gap` the widest gap bridged, mm, or none to go by the
/// drawing's own: a few times the usual one. With them, the ends left loose inside the survey.
pub fn joined(pieces: Vec<Joined>, written: &[P2], gap: Option<f64>) -> (Vec<Joined>, Vec<P2>) {
    let (mut made, mut loose, mut stuck) = once(&pieces, written, gap);
    // A drawing may have gaps of two kinds: between a dashed line's dashes, and those its heights are written in. Once the
    // narrow ones are joined, the wide ones are the usual ones of what is left.
    for _ in 1..KINDS {
        if gap.is_some() || stuck < 2 {
            break;
        }
        let (next, left, still) = once(&made, written, gap);
        if next.len() == made.len() {
            break;
        }
        (made, loose, stuck) = (next, left, still);
    }
    (made, loose)
}

/// The contours `pieces` make by gaps of one kind, the ends left loose inside the survey, and how many have a line ahead of them.
fn once(pieces: &[Joined], written: &[P2], gap: Option<f64>) -> (Vec<Joined>, Vec<P2>, usize) {
    let ends: Vec<End> = pieces
        .iter()
        .enumerate()
        .filter(|(_, p)| !p.closed && p.points.len() > 1)
        .flat_map(|(piece, p)| {
            let end = |at: Option<&P2>, last| Some(End { piece, last, at: *at? });
            [end(p.points.first(), false), end(p.points.last(), true)]
        })
        .flatten()
        .collect();
    let mut mate: Vec<Option<usize>> = vec![None; ends.len()];
    let layer = |i: usize| pieces[ends[i].piece].layer;
    // Those that touch: where more than two meet, the two that run on the straightest.
    let touching = near(&ends, &vec![true; ends.len()], TOUCH);
    let mut met: Vec<(f64, usize, usize)> = Vec::new();
    for (i, js) in touching.iter().enumerate() {
        for &j in js.iter().filter(|j| **j > i && layer(**j) == layer(i) && ends[**j].piece != ends[i].piece) {
            let way = |e: End| out(&pieces[e.piece], e.last, TOUCH);
            met.push((way(ends[i]).dot(way(ends[j])), i, j));
        }
    }
    met.sort_by(|a, b| a.0.total_cmp(&b.0).then((a.1, a.2).cmp(&(b.1, b.2))));
    for (_, i, j) in met {
        if mate[i].is_none() && mate[j].is_none() {
            (mate[i], mate[j]) = (Some(j), Some(i));
        }
    }
    let (loose, stuck) = if gap.is_none_or(|g| g > TOUCH) { bridge(pieces, &ends, written, gap, &mut mate) } else { Default::default() };
    (chains(pieces, &ends, &mate), loose, stuck)
}

/// Pairs the ends that touch nothing across the gaps between them, as cheaply as can be in all: a pair costs its gap's width,
/// more the less the two run on towards each other and less where a height is written in it; an end left loose costs much
/// inside the survey and little at its edge, where contours do end.
fn bridge(pieces: &[Joined], ends: &[End], written: &[P2], gap: Option<f64>, mate: &mut [Option<usize>]) -> (Vec<P2>, usize) {
    let free: Vec<bool> = mate.iter().map(Option::is_none).collect();
    let segments: Vec<(P2, P2, usize)> = pieces
        .iter()
        .enumerate()
        .flat_map(|(k, p)| {
            let last = if p.closed { p.points.last().copied().zip(p.points.first().copied()) } else { None };
            p.points.windows(2).map(|w| (w[0], w[1])).chain(last).map(move |(a, b)| (a, b, k))
        })
        .collect();
    let (lo, hi) = box_of(segments.iter().flat_map(|s| [s.0, s.1]));
    let across = lo.dist(hi);
    let reach = gap.unwrap_or(across * REACH);
    if !(reach > TOUCH && reach.is_finite()) {
        return (Vec::new(), 0);
    }
    let grid = Grid::new(segments);
    let words = Spots::new(written.iter().copied().zip(0..));
    // What a height written between two ends takes off: half where it stands in the middle, nothing by the ends.
    let word = |a: P2, b: P2| {
        let (mid, d) = ((a + b) * 0.5, a.dist(b));
        words.near(mid, d * 0.8, 1).first().map_or(1.0, |(off, _)| (off / d + 0.2).clamp(0.5, 1.0))
    };
    let lengths: Vec<f64> = pieces.iter().map(|p| length(&p.points)).collect();
    let mut pairs: Vec<Pair> = Vec::new();
    for (i, js) in near(ends, &free, reach).into_iter().enumerate() {
        for j in js.into_iter().filter(|j| *j > i) {
            let (a, b) = (ends[i], ends[j]);
            let long = a.at.dist(b.at);
            let (p, q) = (&pieces[a.piece], &pieces[b.piece]);
            if p.layer != q.layer || (a.piece == b.piece && lengths[a.piece] < long * 3.0) {
                continue;
            }
            let way = (b.at - a.at).unit();
            let ahead = way.dot(out(p, a.last, long * 0.5)) - way.dot(out(q, b.last, long * 0.5));
            if ahead < AHEAD {
                continue;
            }
            let own = |s: usize| {
                let (c, d, _) = grid.segments[s];
                [c, d].iter().any(|x| x.dist(a.at) < 1e-6 || x.dist(b.at) < 1e-6)
            };
            if grid.first(a.at, b.at, 0.0, own).is_none() {
                pairs.push(Pair { ends: (i, j), cost: long * (3.0 - ahead) * word(a.at, b.at), long });
            }
        }
    }
    pairs.sort_by(|a, b| a.cost.total_cmp(&b.cost).then(a.ends.cmp(&b.ends)));
    // How wide the drawing's gaps are: where two ends are each other's best.
    let mut seen = HashSet::new();
    let mut sure: Vec<f64> = pairs.iter().filter(|p| seen.insert(p.ends.0) & seen.insert(p.ends.1)).map(|p| p.long).collect();
    sure.sort_by(f64::total_cmp);
    let Some(&usual) = sure.get(sure.len() / 2) else { return (Vec::new(), 0) };
    let widest = gap.unwrap_or(usual * WIDEST);
    pairs.retain(|p| p.long <= widest);
    // Whether the ground is empty beyond an end, `turn` off the way out of it: then it is at the survey's edge.
    let empty = |e: &End, turn: f64| {
        let way = out(&pieces[e.piece], e.last, usual * 0.5);
        let way = way * turn.cos() + way.perp() * turn.sin();
        let own = |s: usize| grid.segments[s].0.dist(e.at) < 1e-6 || grid.segments[s].1.dist(e.at) < 1e-6;
        grid.first(e.at, e.at + way * across, 0.0, own).is_none()
    };
    let loose: Vec<f64> = ends.iter().zip(&free).map(|(e, free)| usual * if !free || empty(e, 0.0) { AT_EDGE } else { INSIDE }).collect();
    let places: HashMap<(usize, usize), usize> = pairs.iter().enumerate().map(|(k, p)| (p.ends, k)).collect();
    let pair_of = |i: usize, j: usize| places.get(&(i.min(j), i.max(j))).copied();
    let line = |k: usize| (ends[pairs[k].ends.0].at, ends[pairs[k].ends.1].at);
    // The bridges that would cross each, by square of the widest.
    let cell = |k: usize| ((line(k).0.0 / widest).floor() as i64, (line(k).0.1 / widest).floor() as i64);
    let mut by: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for k in 0..pairs.len() {
        by.entry(cell(k)).or_default().push(k);
    }
    let crossed: Vec<Vec<usize>> = (0..pairs.len())
        .map(|k| {
            let ((a, b), (x, y)) = (line(k), cell(k));
            (-2..=2)
                .flat_map(|dx| (-2..=2).map(move |dy| (x + dx, y + dy)))
                .filter_map(|c| by.get(&c))
                .flatten()
                .copied()
                .filter(|&m| m != k && cross(a, b, line(m).0, line(m).1))
                .collect()
        })
        .collect();
    let mut of: Vec<Vec<usize>> = vec![Vec::new(); ends.len()];
    for (k, p) in pairs.iter().enumerate() {
        of[p.ends.0].push(k);
        of[p.ends.1].push(k);
    }
    let mut made = vec![false; pairs.len()];
    // Each pair put in where that is cheaper in all than what it puts out, the two ends it frees paired where they can be,
    // until none is.
    for _ in 0..PASSES {
        let mut changed = false;
        for k in 0..pairs.len() {
            if made[k] {
                continue;
            }
            let (i, j) = pairs[k].ends;
            let mut gone: Vec<usize> = crossed[k].iter().copied().filter(|m| made[*m]).collect();
            gone.extend([i, j].iter().filter_map(|e| mate[*e].and_then(|m| pair_of(*e, m))));
            gone.sort_unstable();
            gone.dedup();
            // The ends it frees, each paired with the cheapest that is loose, or left so.
            let mut left: Vec<usize> =
                gone.iter().flat_map(|m| [pairs[*m].ends.0, pairs[*m].ends.1]).filter(|e| *e != i && *e != j).collect();
            let (mut new, mut before, mut after) = (vec![k], 0.0, pairs[k].cost);
            before += gone.iter().map(|m| pairs[*m].cost).sum::<f64>();
            before += [i, j].iter().filter(|e| mate[**e].is_none()).map(|e| loose[*e]).sum::<f64>();
            while let Some(e) = left.pop() {
                let open = |x: usize| x != i && x != j && (mate[x].is_none() || left.contains(&x));
                let taken = |x: usize| new.iter().any(|m: &usize| pairs[*m].ends.0 == x || pairs[*m].ends.1 == x);
                let clear = |m: usize| crossed[m].iter().all(|o| !new.contains(o) && (!made[*o] || gone.contains(o)));
                let saves = |m: usize, x: usize| loose[e] + loose[x] - pairs[m].cost;
                let best = of[e]
                    .iter()
                    .map(|&m| (m, if pairs[m].ends.0 == e { pairs[m].ends.1 } else { pairs[m].ends.0 }))
                    .filter(|&(m, x)| open(x) && !taken(x) && saves(m, x) > 0.0 && clear(m))
                    .max_by(|x, y| saves(x.0, x.1).total_cmp(&saves(y.0, y.1)));
                let Some((m, x)) = best else {
                    after += loose[e];
                    continue;
                };
                after += pairs[m].cost;
                // One that was loose already costs that no more.
                if let Some(at) = left.iter().position(|y| *y == x) {
                    left.remove(at);
                } else {
                    before += loose[x];
                }
                new.push(m);
            }
            if after >= before - 1e-6 {
                continue;
            }
            for m in gone {
                made[m] = false;
                (mate[pairs[m].ends.0], mate[pairs[m].ends.1]) = (None, None);
            }
            for m in new {
                made[m] = true;
                let (x, y) = pairs[m].ends;
                (mate[x], mate[y]) = (Some(y), Some(x));
            }
            changed = true;
        }
        if !changed {
            break;
        }
    }
    let left: Vec<usize> = (0..ends.len()).filter(|i| free[*i] && mate[*i].is_none()).collect();
    let stuck = left.iter().filter(|i| loose[**i] > usual).count();
    // One that runs out along the edge has nothing to one side of its way.
    let inside = |i: &usize| ![0.0, 1.0, -1.0].iter().any(|turn| empty(&ends[*i], *turn));
    (left.into_iter().filter(inside).map(|i| ends[i].at).collect(), stuck)
}

/// The pieces in order along each contour.
fn chains(pieces: &[Joined], ends: &[End], mate: &[Option<usize>]) -> Vec<Joined> {
    let mut of: BTreeMap<(usize, bool), usize> = BTreeMap::new();
    for (i, e) in ends.iter().enumerate() {
        of.insert((e.piece, e.last), i);
    }
    let next = |piece: usize, last: bool| {
        let e = ends.get(mate.get(*of.get(&(piece, last))?).copied().flatten()?)?;
        Some((e.piece, e.last))
    };
    let mut used = vec![false; pieces.len()];
    let mut out: Vec<Joined> = Vec::new();
    for k in 0..pieces.len() {
        if used[k] {
            continue;
        }
        // Back to where the contour begins, or round to this piece again.
        let (mut at, mut from) = (k, false);
        for _ in 0..pieces.len() {
            let Some((p, last)) = next(at, from) else { break };
            (at, from) = (p, !last);
            if p == k {
                break;
            }
        }
        let (begin, mut enter) = (at, from);
        let mut c = Joined { layer: pieces[k].layer, closed: pieces[k].closed, ..Joined::default() };
        loop {
            used[at] = true;
            c.bridges.extend(&pieces[at].bridges);
            let pts = &pieces[at].points;
            let mut add = |p: P2| {
                if c.points.last().is_none_or(|q| q.dist(p) > 1e-6) {
                    c.points.push(p);
                }
            };
            if enter {
                pts.iter().rev().for_each(|p| add(*p))
            } else {
                pts.iter().for_each(|p| add(*p))
            }
            let Some((p, last)) = next(at, !enter) else { break };
            let (a, b) = (c.points.last().copied(), if last { pieces[p].points.last() } else { pieces[p].points.first() });
            if let (Some(a), Some(&b)) = (a, b)
                && a.dist(b) > TOUCH
            {
                c.bridges.push([a, b]);
            }
            if p == begin {
                c.closed = true;
                break;
            }
            if used[p] {
                break;
            }
            (at, enter) = (p, last);
        }
        if c.closed && c.points.len() > 2 && c.points.first().zip(c.points.last()).is_some_and(|(a, b)| a.dist(*b) <= TOUCH) {
            c.points.pop();
        }
        out.push(c);
    }
    out
}
