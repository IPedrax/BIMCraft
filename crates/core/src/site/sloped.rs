//! The ground shaped to a sloped excavation ([the site](../../../../docs/areas/site.md#excavate)): level with what digs
//! under it, and round it a side for each of its edges, a plane at the slope asked for, out to where it meets the ground as
//! it lay.
//!
//! The sides are a roof's slopes the other way up, so they come from the same straight skeleton: two next to each other meet
//! in a hip at an outer corner of the outline and in a valley at an inner one, and an edge whose neighbours close in front of
//! it ends there. What is worked out is where the graded top *folds*: round each outline, along each hip and valley, where a
//! side meets the ground, and where the sides of two diggings meet. Those lines, cut wherever they meet and joined wherever
//! they run straight on, are the points and split lines of the new top, so every side is one flat plane with straight edges
//! whatever the outline's shape, and the ground past them stays as it lay.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::geom::{self, P2};
use crate::model::TOL;
use crate::site::pieces::Top;
use crate::skeleton;
use crate::walls::Plane;

/// Heights nearer than this are one, mm.
const SAME: f64 = 0.001;
/// Two places of the new top nearer than this are one, mm.
const ONE: f64 = 2.0;
/// How far either side of a line its fold is looked for, mm.
const BESIDE: f64 = 5.0;

/// The box round points: its least corner and its greatest.
type Box2 = [P2; 2];

fn boxed<'a>(points: impl IntoIterator<Item = &'a P2>) -> Box2 {
    points.into_iter().fold([P2(f64::INFINITY, f64::INFINITY), P2(f64::NEG_INFINITY, f64::NEG_INFINITY)], |[lo, hi], q| {
        [P2(lo.0.min(q.0), lo.1.min(q.1)), P2(hi.0.max(q.0), hi.1.max(q.1))]
    })
}

fn meets([a, b]: &Box2, [c, d]: &Box2, by: f64) -> bool {
    a.0 <= d.0 + by && c.0 <= b.0 + by && a.1 <= d.1 + by && c.1 <= b.1 + by
}

/// How far `q` is from `ring`'s edges.
pub fn off(ring: &[P2], q: P2) -> f64 {
    geom::ring_edges(ring).map(|(a, b)| geom::dist_to_segment(q, a, b)).fold(f64::INFINITY, f64::min)
}

/// A part of the graded top, one plane over the plan: a digging's own, or one of its sides.
struct Face {
    /// Its outline, then the holes in it.
    loops: Vec<Vec<P2>>,
    around: Box2,
    plane: Plane,
}

impl Face {
    fn new(loops: Vec<Vec<P2>>, plane: Plane) -> Face {
        Face { around: boxed(loops.iter().flatten()), loops, plane }
    }

    fn holds(&self, q: P2) -> bool {
        meets(&self.around, &[q, q], 0.0) && self.loops.iter().filter(|r| geom::contains(r, q)).count() % 2 == 1
    }

    fn off(&self, q: P2) -> f64 {
        self.loops.iter().map(|r| off(r, q)).fold(f64::INFINITY, f64::min)
    }
}

/// The height of `faces` at `q`: of the one over it, else (on an edge between two, where both are as high) of the nearest.
fn height(faces: &[Face], q: P2) -> f64 {
    let over = faces.iter().find(|f| f.holds(q)).or_else(|| faces.iter().min_by(|a, b| a.off(q).total_cmp(&b.off(q))));
    over.map_or(f64::INFINITY, |f| f.plane.at(q))
}

/// One digging: an outline and the plane of the underside over it, with its sides rising from it and falling from it.
pub struct Pad {
    pub ring: Vec<P2>,
    pub under: Plane,
    cut: Vec<Face>,
    fill: Vec<Face>,
}

impl Pad {
    /// The digging under `ring` down to `under`, its sides `slope` (rise over run) steep, over all of `reach`; `fill`, with
    /// the sides falling from it too. Or why it has none.
    pub fn new(ring: &[P2], under: Plane, slope: f64, fill: bool, reach: [P2; 2]) -> Result<Pad, String> {
        let mut ring = ring.to_vec();
        ring.dedup_by(|b, a| a.dist(*b) <= TOL);
        while ring.len() > 1 && ring.first().zip(ring.last()).is_some_and(|(a, b)| a.dist(*b) <= TOL) {
            ring.pop();
        }
        let mut ring = geom::corners(&ring);
        if geom::area(&ring) < 0.0 {
            ring.reverse();
        }
        if ring.len() < 3 || geom::area(&ring) < 1.0 {
            return Err("it has no outline to slope the ground from".into());
        }
        let cut = around(&ring, under, slope, reach)?;
        let fill = if fill { around(&ring, under, -slope, reach)? } else { Vec::new() };
        Ok(Pad { ring, under, cut, fill })
    }

    /// Whether `q` is under it, its outline's edges counted in.
    pub fn over(&self, q: P2) -> bool {
        geom::contains(&self.ring, q) || off(&self.ring, q) <= SAME
    }
}

/// The planes round `ring` (counter-clockwise): `under` over it, and a side from each of its edges, `slope` steep square to
/// the edge, up from it or (negative) down.
fn around(ring: &[P2], under: Plane, slope: f64, [lo, hi]: [P2; 2]) -> Result<Vec<Face>, String> {
    let own = || Face::new(vec![ring.to_vec()], under);
    // The skeleton of what is round it: a box past all the ground, whose edges stay, with the outline a hole in it, whose
    // edges move out. Its time is how high a side stands over the underside carried on, so an edge the underside climbs
    // towards moves faster: its side stands less over it.
    let [least, most] = [P2(lo.0 - 1000.0, lo.1 - 1000.0), P2(hi.0 + 1000.0, hi.1 + 1000.0)];
    let frame = vec![least, P2(most.0, least.1), most, P2(least.0, most.1)];
    let hole: Vec<P2> = ring.iter().rev().copied().collect();
    let mut speeds = vec![0.0; 4];
    let mut planes = Vec::with_capacity(hole.len());
    for (a, b) in geom::ring_edges(&hole) {
        // Out from it: to its left, going clockwise round it.
        let out = (b - a).unit().perp();
        let over = slope - under.g.dot(out);
        if over * slope.signum() < 1e-6 {
            return Err(format!("its underside is steeper than the sides would be: give a `slope` over {:.0}", under.g.length() * 100.0));
        }
        speeds.push(1.0 / over.abs());
        let g = under.g + out * over;
        planes.push(Plane { z: under.at(a) - g.dot(a), g });
    }
    match skeleton::faces(&[frame, hole], &speeds) {
        Ok(found) => {
            let sides = found.into_iter().skip(4).zip(planes).filter(|(loops, _)| !loops.is_empty());
            let sides =
                sides.map(|(loops, plane)| Face::new(loops.into_iter().map(|l| l.into_iter().map(|x| x.0).collect()).collect(), plane));
            Ok(std::iter::once(own()).chain(sides).collect())
        }
        Err(why) => Err(format!("its sides can't be worked out ({why}): simplify its outline")),
    }
}

/// The ground as it lies: the pieces of its top, each convex with its plane.
pub struct Lay {
    pieces: Top,
    boxes: Vec<Box2>,
}

impl Lay {
    pub fn new(pieces: Top) -> Lay {
        Lay { boxes: pieces.iter().map(|(r, _)| boxed(r)).collect(), pieces }
    }

    /// Its height at `q`; none off it.
    pub fn at(&self, q: P2) -> Option<f64> {
        let mut near: Option<(f64, f64)> = None;
        for (_, (ring, plane)) in self.pieces.near(&[q.0 - TOL, q.1 - TOL, q.0 + TOL, q.1 + TOL]) {
            if geom::contains(ring, q) {
                return Some(plane.at(q));
            }
            let d = off(ring, q);
            if d <= TOL && near.is_none_or(|(best, _)| d < best) {
                near = Some((d, plane.at(q)));
            }
        }
        near.map(|x| x.1)
    }

    /// The box round all of it.
    pub fn around(&self) -> [P2; 2] {
        boxed(self.pieces.iter().flat_map(|(r, _)| r))
    }
}

/// How high the ground stands at `q`, `lies` high as it lay, once it is graded to `pads`: under each side that climbs where
/// it is higher, and with `fill` over each that falls where it is lower; never over what stands there.
pub fn graded(pads: &[Pad], fill: bool, q: P2, lies: f64) -> f64 {
    let mut z = lies;
    for pad in pads {
        let high = height(&pad.cut, q);
        if lies > high {
            z = z.min(high);
        } else if fill {
            let low = height(&pad.fill, q);
            if lies < low {
                z = z.max(low);
            }
        }
    }
    pads.iter().filter(|p| z > p.under.at(q) && p.over(q)).fold(z, |z, p| z.min(p.under.at(q)))
}

/// A line the new top may fold along.
#[derive(Clone, Copy)]
struct Seg {
    a: P2,
    b: P2,
    /// A fold of the ground as it lay, which stays one where the ground does.
    own: bool,
}

/// The parts of the line where planes `p` and `q` are one height that lie in the box `within`, as one segment.
fn level(p: &Plane, q: &Plane, [lo, hi]: &Box2) -> Option<(P2, P2)> {
    let g = p.g - q.g;
    let steep = g.length();
    if steep < 1e-9 {
        return None;
    }
    let middle = (*lo + *hi) * 0.5;
    let n = g * (1.0 / steep);
    let on = middle - n * ((p.at(middle) - q.at(middle)) / steep);
    let (along, far) = (n.perp(), lo.dist(*hi) + on.dist(middle));
    let (mut from, mut to) = (-far, far);
    // Cut by each side of the box.
    for (n, d) in [(P2(1.0, 0.0), hi.0), (P2(-1.0, 0.0), -lo.0), (P2(0.0, 1.0), hi.1), (P2(0.0, -1.0), -lo.1)] {
        let (at, by) = (d - on.dot(n), along.dot(n));
        if by.abs() < 1e-12 {
            if at < 0.0 {
                return None;
            }
        } else if by > 0.0 {
            to = to.min(at / by);
        } else {
            from = from.max(at / by);
        }
    }
    (to - from > SAME).then(|| (on + along * from, on + along * to))
}

/// The parts of `a`–`b` for which `keep` holds at their middles, cut where they cross the edges of `loops`.
fn parts(a: P2, b: P2, loops: &[&[P2]], keep: impl Fn(P2) -> bool) -> Vec<(P2, P2)> {
    let mut at = vec![0.0, 1.0];
    at.extend(loops.iter().flat_map(|r| geom::ring_edges(r)).filter_map(|(c, d)| geom::crossing(a, b, c, d)));
    at.sort_by(f64::total_cmp);
    at.windows(2).map(|w| (a + (b - a) * w[0], a + (b - a) * w[1])).filter(|(p, q)| p.dist(*q) > SAME && keep((*p + *q) * 0.5)).collect()
}

/// Everything the graded top may fold along.
fn candidates(pads: &[Pad], fill: bool, lay: &Lay) -> Vec<Seg> {
    let mut out: Vec<Seg> = Vec::new();
    let sets: Vec<&Vec<Face>> = pads.iter().flat_map(|p| std::iter::once(&p.cut).chain(fill.then_some(&p.fill))).collect();
    let ground = lay.around();
    // Round each digging and between its sides.
    for face in sets.iter().flat_map(|s| s.iter()) {
        out.extend(face.loops.iter().flat_map(|r| geom::ring_edges(r)).map(|(a, b)| Seg { a, b, own: false }));
    }
    // Where each meets the ground; and the folds of the ground it stops at.
    let mut touched = vec![false; lay.pieces.len()];
    for face in sets.iter().flat_map(|s| s.iter()) {
        let loops: Vec<&[P2]> = face.loops.iter().map(Vec::as_slice).collect();
        for (((ring, plane), around), touched) in lay.pieces.iter().zip(&lay.boxes).zip(&mut touched) {
            if !meets(around, &face.around, 0.0) {
                continue;
            }
            let (lo, hi) = ring
                .iter()
                .map(|q| plane.at(*q) - face.plane.at(*q))
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), d| (l.min(d), h.max(d)));
            if lo >= 0.0 || hi <= 0.0 {
                continue;
            }
            let Some((a, b)) = level(plane, &face.plane, around) else { continue };
            for (a, b) in parts(a, b, &[ring.as_slice()], |q| geom::contains(ring, q)) {
                for (a, b) in parts(a, b, &loops, |q| face.holds(q)) {
                    out.push(Seg { a, b, own: false });
                    *touched = true;
                }
            }
        }
    }
    for ((ring, _), _) in lay.pieces.iter().zip(&touched).filter(|(_, t)| **t) {
        out.extend(geom::ring_edges(ring).map(|(a, b)| Seg { a, b, own: true }));
    }
    // Where the sides of two diggings meet.
    for (i, one) in pads.iter().enumerate() {
        for two in pads.iter().skip(i + 1) {
            for (f, g) in [(&one.cut, &two.cut), (&one.fill, &two.fill)] {
                for (f, g) in f.iter().flat_map(|f| g.iter().map(move |g| (f, g))) {
                    let lo = P2(f.around[0].0.max(g.around[0].0).max(ground[0].0), f.around[0].1.max(g.around[0].1).max(ground[0].1));
                    let hi = P2(f.around[1].0.min(g.around[1].0).min(ground[1].0), f.around[1].1.min(g.around[1].1).min(ground[1].1));
                    if lo.0 >= hi.0 || lo.1 >= hi.1 {
                        continue;
                    }
                    let Some((a, b)) = level(&f.plane, &g.plane, &[lo, hi]) else { continue };
                    let loops: Vec<&[P2]> = f.loops.iter().chain(&g.loops).map(Vec::as_slice).collect();
                    out.extend(parts(a, b, &loops, |q| f.holds(q) && g.holds(q)).into_iter().map(|(a, b)| Seg { a, b, own: false }));
                }
            }
        }
    }
    out
}

/// Places taken as one within [`ONE`], the first to be there giving where, found by the cells of a grid that wide.
#[derive(Default)]
struct Places {
    at: Vec<P2>,
    cells: HashMap<(i64, i64), Vec<usize>>,
}

impl Places {
    fn of(&mut self, q: P2) -> usize {
        let (x, y) = ((q.0 / ONE).floor() as i64, (q.1 / ONE).floor() as i64);
        let near = (-1..=1)
            .flat_map(|i| (-1..=1).map(move |j| (x.saturating_add(i), y.saturating_add(j))))
            .filter_map(|c| self.cells.get(&c))
            .flatten()
            .filter_map(|i| Some((*i, self.at.get(*i)?.dist(q))))
            .filter(|(_, d)| *d <= ONE)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((i, _)) = near {
            return i;
        }
        self.at.push(q);
        self.cells.entry((x, y)).or_default().push(self.at.len() - 1);
        self.at.len() - 1
    }
}

/// The folds of the graded top.
#[derive(Default)]
pub struct Folds {
    /// Each place a line ends or bends, with its height.
    pub points: Vec<(P2, f64)>,
    /// Each line, as two of `points`, the gradings' first and then those of the ground as it lay (`own` on).
    pub lines: Vec<(usize, usize)>,
    pub own: usize,
}

/// Where the ground `lay` folds once it is graded to `pads`: `edges` the ground's outline and holes, `fixed` its own points
/// and corners, which the new places near them are.
pub fn folds(pads: &[Pad], fill: bool, lay: &Lay, edges: &[(P2, P2)], fixed: &[P2]) -> Folds {
    let all = candidates(pads, fill, lay);
    let cutters: Vec<(P2, P2)> = all.iter().map(|s| (s.a, s.b)).chain(edges.iter().copied()).collect();
    let boxes: Vec<Box2> = cutters.iter().map(|(a, b)| boxed([a, b])).collect();
    // A survey's points are many, and few of them where the grading is.
    let reach = boxed(all.iter().flat_map(|s| [&s.a, &s.b]));
    let beside: Vec<&P2> = fixed.iter().filter(|q| meets(&reach, &[**q, **q], TOL)).collect();
    let mut places = Places::default();
    for q in edges.iter().map(|e| &e.0).chain(pads.iter().flat_map(|p| &p.ring)).chain(fixed) {
        places.of(*q);
    }
    let shape = |q: P2| lay.at(q).map(|lies| (graded(pads, fill, q, lies), lies));
    let mut lines: BTreeMap<(usize, usize), bool> = BTreeMap::new();
    for seg in &all {
        let around = boxed([&seg.a, &seg.b]);
        let long = seg.a.dist(seg.b);
        // Cut where another crosses it, or ends on it, and at the ground's own points.
        let mut at = vec![0.0, long];
        for ((c, d), other) in cutters.iter().zip(&boxes) {
            if !meets(&around, other, TOL) {
                continue;
            }
            at.extend(geom::crossing(seg.a, seg.b, *c, *d).map(|t| t * long));
            at.extend(
                [*c, *d]
                    .into_iter()
                    .filter(|q| geom::dist_to_segment(*q, seg.a, seg.b) <= 0.01)
                    .map(|q| geom::param_on_segment(q, seg.a, seg.b) * long),
            );
        }
        at.extend(
            beside
                .iter()
                .filter(|q| meets(&around, &[***q, ***q], TOL) && geom::dist_to_segment(***q, seg.a, seg.b) <= TOL)
                .map(|q| geom::param_on_segment(**q, seg.a, seg.b) * long),
        );
        at.sort_by(f64::total_cmp);
        at.dedup_by(|b, a| *b - *a <= SAME);
        let way = (seg.b - seg.a).unit();
        for w in at.windows(2) {
            let (a, b) = (seg.a + way * w[0], seg.a + way * w[1]);
            let middle = (a + b) * 0.5;
            // A line of the grading, or of the ground beside it, only where the top does fold along it.
            let Some((z, lies)) = shape(middle) else { continue };
            let sides = [shape(middle + way.perp() * BESIDE), shape(middle - way.perp() * BESIDE)];
            let graded = [Some((z, lies))].iter().chain(&sides).flatten().any(|(z, lies)| (z - lies).abs() > SAME);
            let bends = match sides {
                [Some(l), Some(r)] => (l.0 + r.0 - 2.0 * z).abs() > SAME,
                // Along the ground's edge there is only one side of it.
                _ => graded,
            };
            if !bends || (if seg.own { (z - lies).abs() > SAME } else { !graded }) {
                continue;
            }
            let (i, j) = (places.of(a), places.of(b));
            if i != j {
                let own = lines.entry((i.min(j), i.max(j))).or_insert(seg.own);
                *own &= seg.own;
            }
        }
    }
    let stays = pads.iter().flat_map(|p| &p.ring).chain(fixed).map(|q| places.of(*q)).collect();
    let z = places.at.iter().map(|q| shape(*q).map_or(0.0, |x| x.0)).collect();
    joined(places.at, z, lines, &stays)
}

/// `lines` between places `at`, `z` high, two that run straight on into each other made one where nothing else meets them
/// and it is none of `stays`.
fn joined(at: Vec<P2>, z: Vec<f64>, mut lines: BTreeMap<(usize, usize), bool>, stays: &HashSet<usize>) -> Folds {
    let mut next: Vec<Vec<usize>> = vec![Vec::new(); at.len()];
    for (i, j) in lines.keys() {
        next[*i].push(*j);
        next[*j].push(*i);
    }
    for i in 0..at.len() {
        let &[a, b] = next[i].as_slice() else { continue };
        let (Some(first), Some(second)) = (lines.get(&(i.min(a), i.max(a))).copied(), lines.get(&(i.min(b), i.max(b))).copied()) else {
            continue;
        };
        let along = geom::param_on_segment(at[i], at[a], at[b]);
        let straight = geom::dist_to_segment(at[i], at[a], at[b]) <= 0.05 && (z[a] + (z[b] - z[a]) * along - z[i]).abs() <= 0.02;
        if stays.contains(&i) || first != second || !straight || next[a].contains(&b) {
            continue;
        }
        lines.remove(&(i.min(a), i.max(a)));
        lines.remove(&(i.min(b), i.max(b)));
        lines.insert((a.min(b), a.max(b)), first);
        next[i].clear();
        for (from, to) in [(a, b), (b, a)] {
            next[from].retain(|x| *x != i);
            next[from].push(to);
        }
    }
    // Only the places a line is at, numbered anew.
    let mut number: Vec<Option<usize>> = vec![None; at.len()];
    let mut out = Folds::default();
    for own in [false, true] {
        for (i, j) in lines.iter().filter(|(_, o)| **o == own).map(|(l, _)| *l) {
            let mut place = |i: usize| {
                *number[i].get_or_insert_with(|| {
                    out.points.push((at[i], z[i]));
                    out.points.len() - 1
                })
            };
            let line = (place(i), place(j));
            out.lines.push(line);
        }
        if !own {
            out.own = out.lines.len();
        }
    }
    out
}
