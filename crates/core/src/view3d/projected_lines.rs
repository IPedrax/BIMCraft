//! Where a trace's paths ([`super::projected_edges`]) lie exactly. The pixels say which edges show and what they run between,
//! to a pixel; the surfaces say where: on a side of one of them, where the two planes meet, or where the cut goes through
//! them. A stretch that lies on none of these (a curve of facets smaller than a pixel) keeps the trace's own points. One that
//! only crosses from side to side of a strip narrower than a pixel, where the pixels lose it and find it again, is no edge.

use std::collections::{HashMap, HashSet};

use super::projected_edges::Path;
use super::{Camera, Clip, P3, Scene, cross, dot, sub};
use crate::geom::P2;

/// How far, px, a trace's point may lie from the edge it traces: half a pixel for the grid, one for its simplifying.
const NEAR: f64 = 1.6;
/// How far, px, a corner may move to where its two edges meet.
const CORNER: f64 = 4.0;
/// A stretch shorter than this, px, runs only roughly the way its edge does, the pixels being so few.
const SHORT: f64 = 5.0;
/// The side, px, of the squares the surfaces' sides are looked up by.
const CELL: f64 = 64.0;
/// The most pixels past the picture a side is looked up in.
const PAST: f64 = 4.0 * CELL;
/// How far apart, px, two bits of one line are that meet.
const TOUCH: f64 = 1e-3;

/// A traced path's points, in the window's pixels.
#[derive(Debug)]
pub(crate) struct Line<K> {
    pub(crate) points: Vec<P2>,
    pub(crate) key: K,
    pub(crate) closed: bool,
}

/// Where a stretch of a path lies, and the ends of the side it is, if it is one.
type Found = (Straight, Option<[P2; 2]>);

/// A bit of a model's edge, with the edge's own ends where they are known.
type Bit<K> = (Line<K>, Option<[P2; 2]>);

/// `bits`, those of two points that lie one after the other on one straight and are drawn alike made one, where they meet or are
/// bits of one edge no more than `gap` px apart: the pixels break an edge where it runs a hair from another. Never past an edge's
/// end, so two edges in a row stay two.
pub(super) fn joined<K: Clone + PartialEq>(bits: Vec<Bit<K>>, gap: f64) -> Vec<Line<K>> {
    /// A bit on its straight: which straight, its direction, from where to where on it, and its edge's own.
    struct On<K> {
        name: (i64, i64),
        along: P2,
        span: (f64, f64),
        edge: (f64, f64),
        line: Line<K>,
    }
    let (mut on, mut out) = (Vec::new(), Vec::new());
    for (line, edge) in bits {
        let straight = match line.points[..] {
            [a, b] if !line.closed && far(a, b) > TOUCH => Straight::through(a, b),
            _ => None,
        };
        let Some(Straight { at, along: d }) = straight else {
            out.push(line);
            continue;
        };
        let along = if d.0 < -1e-9 || (d.0.abs() <= 1e-9 && d.1 < 0.0) { P2(-d.0, -d.1) } else { d };
        let t = |p: P2| p.0 * along.0 + p.1 * along.1;
        let spans = |[a, b]: [P2; 2]| (t(a).min(t(b)), t(a).max(t(b)));
        let off = along.0 * at.1 - along.1 * at.0;
        let Some(&[a, b]) = line.points.first_chunk::<2>() else { continue };
        let span = spans([a, b]);
        let name = ((along.1.atan2(along.0) * 1e5).round() as i64, (off * 20.0).round() as i64);
        on.push(On { name, along, span, edge: edge.map_or(span, spans), line });
    }
    on.sort_by(|x, y| x.name.cmp(&y.name).then(x.span.0.total_cmp(&y.span.0)));
    for run in on.chunk_by(|x, y| x.name == y.name) {
        // What lies alike along it, by how it is drawn: most often one.
        let mut kinds: Vec<Vec<&On<K>>> = Vec::new();
        for x in run {
            match kinds.iter_mut().find(|k| k.first().is_some_and(|f| f.line.key == x.line.key)) {
                Some(kind) => kind.push(x),
                None => kinds.push(vec![x]),
            }
        }
        for kind in kinds {
            // The longest says best where the straight lies: the rest are carried onto it.
            let Some(best) = kind.iter().max_by(|x, y| (x.span.1 - x.span.0).total_cmp(&(y.span.1 - y.span.0))) else { continue };
            let Some(&base) = best.line.points.first() else { continue };
            let from = base.0 * best.along.0 + base.1 * best.along.1;
            let at = |t: f64| P2(base.0 + best.along.0 * (t - from), base.1 + best.along.1 * (t - from));
            // Each bit joined so far, and how far the edge it ends on goes.
            let mut spans: Vec<((f64, f64), f64)> = Vec::new();
            for x in &kind {
                let on_one = |((_, to), edge): &((f64, f64), f64)| {
                    x.span.0 <= to + TOUCH || (x.span.0 <= to + gap && (*edge >= x.span.0 - TOUCH || x.edge.0 <= to + TOUCH))
                };
                match spans.last_mut().filter(|last| on_one(last)) {
                    Some(last) => *last = ((last.0.0, last.0.1.max(x.span.1)), last.1.max(x.edge.1)),
                    None => spans.push((x.span, x.edge.1)),
                }
            }
            out.extend(spans.into_iter().map(|((s, t), _)| Line { points: vec![at(s), at(t)], key: best.line.key.clone(), closed: false }));
        }
    }
    out
}

/// A line of the picture: a point on it and its direction, of length 1.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Straight {
    at: P2,
    along: P2,
}

impl Straight {
    fn through(a: P2, b: P2) -> Option<Straight> {
        let (d, l) = (b - a, (b.0 - a.0).hypot(b.1 - a.1));
        (l.is_finite() && l > 1e-6 && a.is_finite()).then_some(Straight { at: a, along: P2(d.0 / l, d.1 / l) })
    }

    /// Where `a x + b y + c` is 0, by its point nearest `near`; none where it hardly changes across the picture.
    fn level([a, b, c]: P3, near: P2) -> Option<Straight> {
        let l = a.hypot(b);
        if !(l.is_finite() && c.is_finite() && l > 1e-6) {
            return None;
        }
        let d = (a * near.0 + b * near.1 + c) / l;
        Some(Straight { at: P2(near.0 - d * a / l, near.1 - d * b / l), along: P2(-b / l, a / l) })
    }

    fn foot(&self, p: P2) -> P2 {
        let t = (p.0 - self.at.0) * self.along.0 + (p.1 - self.at.1) * self.along.1;
        P2(self.at.0 + t * self.along.0, self.at.1 + t * self.along.1)
    }

    fn away(&self, p: P2) -> f64 {
        far(p, self.foot(p))
    }

    /// How nearly it runs as `other` does: 1 along it, 0 square to it.
    fn runs(&self, other: &Straight) -> f64 {
        (self.along.0 * other.along.0 + self.along.1 * other.along.1).abs()
    }

    /// Where it meets `other`, if that is near `p`.
    fn meets(&self, other: &Straight, p: P2) -> Option<P2> {
        let cross = self.along.0 * other.along.1 - self.along.1 * other.along.0;
        if cross.abs() < 1e-3 {
            return None;
        }
        let d = other.at - self.at;
        let t = (d.0 * other.along.1 - d.1 * other.along.0) / cross;
        let q = P2(self.at.0 + t * self.along.0, self.at.1 + t * self.along.1);
        (far(p, q) <= CORNER).then_some(q)
    }
}

fn far(a: P2, b: P2) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// The point of segment `a`-`b` nearest `p`.
fn nearest(a: P2, b: P2, p: P2) -> P2 {
    let d = b - a;
    let l = d.0 * d.0 + d.1 * d.1;
    let t = if l > 0.0 { (((p.0 - a.0) * d.0 + (p.1 - a.1) * d.1) / l).clamp(0.0, 1.0) } else { 0.0 };
    P2(a.0 + d.0 * t, a.1 + d.1 * t)
}

/// The part of `a`-`b` that lies between `lo` and `hi` on both axes.
fn within(a: P2, b: P2, lo: P2, hi: P2) -> Option<[P2; 2]> {
    let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
    for (from, by, lo, hi) in [(a.0, b.0 - a.0, lo.0, hi.0), (a.1, b.1 - a.1, lo.1, hi.1)] {
        if by == 0.0 {
            if from < lo || from > hi {
                return None;
            }
            continue;
        }
        let (p, q) = ((lo - from) / by, (hi - from) / by);
        (t0, t1) = (t0.max(p.min(q)), t1.min(p.max(q)));
    }
    let at = |t: f64| P2(a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
    (t0 <= t1).then(|| [at(t0), at(t1)])
}

/// The sides of the planes a trace shows, on the picture: those a plane ends at, and those its surface turns from the viewer at
/// (a curve's outline), by plane and square of the picture.
struct Sides {
    sides: Vec<[P2; 2]>,
    by: HashMap<(u32, i32, i32), Vec<u32>>,
}

impl Sides {
    fn of(scene: &Scene, planes: &HashSet<u32>, cam: &Camera, place: &dyn Fn(P3) -> P2, size: P2) -> Sides {
        type Corner = [i64; 3];
        let (project, eye) = (cam.projector(), cam.eye());
        let name = |p: P3| p.map(|x| (x * 1e3).round() as i64);
        // Each side by its plane and its corners to a micron: how many triangles have it, and which way round each lies.
        let mut found: Vec<(u32, Corner, Corner, bool, [P2; 2])> = Vec::new();
        for (i, plane) in scene.planes.iter().enumerate() {
            if !planes.contains(plane) {
                continue;
            }
            let Some(t) = scene.tris.get(i) else { continue };
            let at = t.p.map(place);
            // Which way it faces. In perspective the eye says, as a corner may be behind it, where nothing has a place.
            let turn = match eye {
                Some(eye) => -dot(cross(sub(t.p[1], t.p[0]), sub(t.p[2], t.p[0])), sub(eye, t.p[0])),
                None => (at[1].0 - at[0].0) * (at[2].1 - at[0].1) - (at[1].1 - at[0].1) * (at[2].0 - at[0].0),
            };
            let names = t.p.map(name);
            for (j, k) in [(0, 1), (1, 2), (2, 0)] {
                let (a, b) = (names[j], names[k]);
                let ends = if eye.is_none() { Some([at[j], at[k]]) } else { project.line_in_front(t.p[j], t.p[k]).map(|e| e.map(place)) };
                if a != b
                    && let Some(ends) = ends.filter(|e| e.iter().all(|p| p.is_finite()))
                {
                    // Where the third corner lies of the side taken from its lesser corner: the same for the two triangles of a
                    // fold, where the surface turns from the viewer, and the other for two side by side.
                    found.push((*plane, a.min(b), a.max(b), (turn > 0.0) == (a < b), ends));
                }
            }
        }
        found.sort_unstable_by_key(|s| (s.0, s.1, s.2, s.3));
        let mut all = Sides { sides: Vec::new(), by: HashMap::new() };
        for on in found.chunk_by(|a, b| (a.0, a.1, a.2) == (b.0, b.1, b.2)) {
            if let [x, y] = on
                && x.3 != y.3
            {
                continue;
            }
            let Some(&(plane, .., [a, b])) = on.first() else { continue };
            let Some([a, b]) = within(a, b, P2(-PAST, -PAST), P2(size.0 + PAST, size.1 + PAST)) else { continue };
            let n = all.sides.len() as u32;
            all.sides.push([a, b]);
            // The squares it goes through, a column of them at a time.
            let (l, r) = if a.0 <= b.0 { (a, b) } else { (b, a) };
            let cell = |v: f64| (v / CELL).floor() as i32;
            for x in cell(l.0 - NEAR)..=cell(r.0 + NEAR) {
                let (from, to) = (f64::from(x) * CELL - NEAR, f64::from(x + 1) * CELL + NEAR);
                let Some([p, q]) = within(l, r, P2(from, f64::NEG_INFINITY), P2(to, f64::INFINITY)) else { continue };
                for y in cell(p.1.min(q.1) - NEAR)..=cell(p.1.max(q.1) + NEAR) {
                    all.by.entry((plane, x, y)).or_default().push(n);
                }
            }
        }
        all
    }

    /// The sides of `plane` in the square of the picture that holds `p`: every one within [`NEAR`] of it.
    fn at(&self, plane: u32, p: P2) -> impl Iterator<Item = [P2; 2]> + '_ {
        let cell = |v: f64| (v / CELL).floor() as i32;
        self.by.get(&(plane, cell(p.0), cell(p.1))).into_iter().flatten().filter_map(|n| self.sides.get(*n as usize).copied())
    }
}

/// What ends the surfaces of a picture where they go on: a section's clip, or a 3D view's section box, if it has one.
#[derive(Clone, Copy)]
pub(super) enum Ends<'a> {
    Clip(&'a Clip),
    Box(Option<(P3, P3)>),
}

/// `paths`, traced of `scene`'s picture through `cam` and what `cut` leaves of it, in the window from pixel `from`, each point
/// where the surfaces it runs between say it is. An edge the pixels break is whole over gaps of no more than `gap` px ([`joined`]).
pub(super) fn placed<K: Clone + PartialEq>(
    scene: &Scene,
    (cam, cut): (&Camera, Ends<'_>),
    from: (u32, u32),
    paths: Vec<Path<K>>,
    gap: f64,
) -> Vec<Line<K>> {
    let project = cam.projector();
    let from = P2(f64::from(from.0), f64::from(from.1));
    let place = |p: P3| {
        let (x, y, _) = project.at(p);
        P2(x, y) - from
    };
    let plane = |t: u32| scene.planes.get(t as usize).copied();
    let planes: HashSet<u32> =
        paths.iter().flat_map(|p| &p.between).flat_map(|(t, other)| [Some(*t), *other]).flatten().filter_map(plane).collect();
    let sides = Sides::of(scene, &planes, cam, &place, P2(f64::from(cam.width), f64::from(cam.height)));
    // How near the camera a triangle's plane is at each pixel: `a x + b y + c`, in perspective too ([`super::Projector::at`]).
    let depth = |t: u32| -> Option<P3> {
        let p = scene.tris.get(t as usize)?.p;
        let (parts, count) = project.in_front(&p);
        let part = parts.first().filter(|_| count > 0)?;
        let [a, b, c] = super::weighed(&p, part).map(|p| {
            let (x, y, z) = project.at(p);
            (P2(x, y) - from, z)
        });
        let (u, v) = (b.0 - a.0, c.0 - a.0);
        let area = u.0 * v.1 - u.1 * v.0;
        if area.is_nan() || area.abs() < 1e-9 {
            return None;
        }
        let (du, dv) = (b.1 - a.1, c.1 - a.1);
        let (kx, ky) = ((du * v.1 - dv * u.1) / area, (dv * u.0 - du * v.0) / area);
        Some([kx, ky, a.1 - kx * a.0.0 - ky * a.0.1])
    };
    let crop = match cut {
        Ends::Clip(clip) => vec![
            Straight { at: P2(clip.x.0, 0.0) - P2(from.0, 0.0), along: P2(0.0, 1.0) },
            Straight { at: P2(clip.x.1, 0.0) - P2(from.0, 0.0), along: P2(0.0, 1.0) },
            Straight { at: P2(0.0, clip.y.0) - P2(0.0, from.1), along: P2(1.0, 0.0) },
            Straight { at: P2(0.0, clip.y.1) - P2(0.0, from.1), along: P2(1.0, 0.0) },
        ],
        Ends::Box(_) => Vec::new(),
    };
    let depths: Vec<f64> = match cut {
        Ends::Clip(clip) => [Some(clip.near), clip.far.map(|f| clip.near - f)].into_iter().flatten().collect(),
        Ends::Box(_) => Vec::new(),
    };
    // Where the section box's faces go through a triangle.
    let boxed = |t: u32| -> Vec<Straight> {
        let (Ends::Box(Some((lo, hi))), Some(t)) = (cut, scene.tris.get(t as usize)) else { return Vec::new() };
        let faces = (0..3).flat_map(|k| [(k, lo[k]), (k, hi[k])]);
        faces
            .filter_map(|(k, at)| {
                let mut on = [(0, 1), (1, 2), (2, 0)].into_iter().filter_map(|(i, j)| {
                    let (a, b) = (t.p[i], t.p[j]);
                    let (da, db) = (a[k] - at, b[k] - at);
                    ((da > 0.0) != (db > 0.0)).then(|| super::add(a, super::mul(super::sub(b, a), da / (da - db))))
                });
                let [a, b] = project.line_in_front(on.next()?, on.next()?)?;
                Straight::through(place(a), place(b))
            })
            .collect()
    };
    // The line a stretch from `a` to `b` lies on: the nearest to both its ends. With it the ends of the side it is, if it is one.
    let line = |a: P2, b: P2, (front, other): (u32, Option<u32>)| -> Option<Found> {
        let middle = P2((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
        let traced = Straight::through(a, b)?;
        let least = if far(a, b) < SHORT { 0.5 } else { 0.8 };
        let mut best: Option<(f64, Straight, Option<[P2; 2]>)> = None;
        let mut take = |s: Option<Straight>, side: Option<[P2; 2]>, more: f64| {
            let Some(s) = s else { return };
            let off = s.away(a).max(s.away(b));
            // It lies near lines that cross it too: it takes one that runs its way.
            if off <= NEAR && s.runs(&traced) >= least && best.is_none_or(|(d, ..)| off + more < d) {
                best = Some((off + more, s, side));
            }
        };
        for p in [Some(front), other].into_iter().flatten().filter_map(plane) {
            for [p, q] in sides.at(p, middle) {
                if far(nearest(p, q, middle), middle) <= NEAR {
                    take(Straight::through(p, q), Some([p, q]), 0.0);
                }
            }
        }
        // Then where the two meet, and where the cut or the crop ends the one in front: a side as near wins.
        let own = depth(front);
        if let (Some(own), Some(other)) = (own, other.and_then(depth)) {
            take(Straight::level([own[0] - other[0], own[1] - other[1], own[2] - other[2]], middle), None, 0.05);
        }
        for z in &depths {
            take(own.and_then(|[a, b, c]| Straight::level([a, b, c - z], middle)), None, 0.05);
        }
        boxed(front).into_iter().for_each(|s| take(Some(s), None, 0.05));
        crop.iter().for_each(|s| take(Some(*s), None, 0.05));
        best.map(|(_, s, side)| (s, side))
    };
    let grid = |[x, y]: [u32; 2]| P2(f64::from(x), f64::from(y));
    let found: Vec<Vec<Option<Found>>> = paths
        .iter()
        .map(|p| p.points.windows(2).zip(&p.between).map(|(w, between)| line(grid(w[0]), grid(w[1]), *between)).collect())
        .collect();
    let lines: Vec<Vec<Option<Straight>>> = found.iter().map(|own| own.iter().map(|l| l.map(|(s, _)| s)).collect()).collect();
    // What ends at each corner of the grid: where a path stops, others go on or stop too.
    let mut ends: HashMap<[u32; 2], Vec<Straight>> = HashMap::new();
    for (path, own) in paths.iter().zip(&lines).filter(|(p, _)| !p.closed) {
        for (point, line) in [(path.points.first(), own.first()), (path.points.last(), own.last())] {
            if let (Some(point), Some(Some(line))) = (point, line) {
                ends.entry(*point).or_default().push(*line);
            }
        }
    }
    // A point on no line known: the nearest of the sides of what it lies between, if one is near.
    let alone = |p: P2, between: &(u32, Option<u32>)| {
        let near = [Some(between.0), between.1].into_iter().flatten().filter_map(plane).flat_map(|plane| sides.at(plane, p));
        near.map(|[a, b]| nearest(a, b, p)).filter(|q| far(*q, p) <= NEAR).min_by(|a, b| far(*a, p).total_cmp(&far(*b, p))).unwrap_or(p)
    };
    // Whether a short stretch on no line only crosses the sides near it, none of which runs its way.
    let crosses = |a: P2, b: P2, between: &(u32, Option<u32>)| {
        let middle = P2((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
        let Some(own) = Straight::through(a, b).filter(|_| far(a, b) < SHORT) else { return false };
        let near = [Some(between.0), between.1].into_iter().flatten().filter_map(plane).flat_map(|plane| sides.at(plane, middle));
        let runs = near
            .filter(|[p, q]| far(nearest(*p, *q, middle), middle) <= NEAR)
            .filter_map(|[p, q]| Some(Straight::through(p, q)?.runs(&own)));
        runs.reduce(f64::max).is_some_and(|most| most < 0.5)
    };
    let nearest_to = |p: P2, met: &mut dyn Iterator<Item = P2>| met.min_by(|a, b| far(*a, p).total_cmp(&far(*b, p)));
    let mut placed = Vec::with_capacity(paths.len());
    for ((path, own), found) in paths.into_iter().zip(&lines).zip(&found) {
        let last = path.points.len().saturating_sub(1);
        // Where each point goes: where the stretch before it ends, and where the one after it starts.
        let mut at: Vec<(P2, P2)> = Vec::with_capacity(path.points.len());
        for (i, corner) in path.points.iter().enumerate() {
            let p = grid(*corner);
            let before = if i > 0 { Some(i - 1) } else { path.closed.then(|| last.saturating_sub(1)) };
            let after = if i < last { Some(i) } else { path.closed.then_some(0) };
            let of = |k: Option<usize>| k.and_then(|k| own.get(k).copied().flatten());
            let Some(between) = before.or(after).and_then(|k| path.between.get(k)) else { continue };
            let (l, r) = (of(before), of(after));
            at.push(match (before.is_some() && after.is_some(), l, r) {
                // Two sides side by side, a step too small to see between them: each to where it stops.
                (true, Some(l), Some(r)) => l.meets(&r, p).map_or_else(|| (l.foot(p), r.foot(p)), |q| (q, q)),
                (true, Some(l), None) | (true, None, Some(l)) => (l.foot(p), l.foot(p)),
                (true, None, None) => {
                    let q = alone(p, between);
                    (q, q)
                }
                (false, l, r) => {
                    let there = ends.get(corner).map_or(&[][..], Vec::as_slice);
                    let met = match l.or(r) {
                        Some(l) => Some(nearest_to(p, &mut there.iter().filter_map(|o| l.meets(o, p))).unwrap_or_else(|| l.foot(p))),
                        None => {
                            let pairs = there.iter().enumerate().flat_map(|(k, a)| there.iter().skip(k + 1).map(move |b| (a, b)));
                            nearest_to(p, &mut pairs.filter_map(|(a, b)| a.meets(b, p)))
                                .or_else(|| nearest_to(p, &mut there.iter().map(|o| o.foot(p))))
                        }
                    };
                    let q = met.unwrap_or_else(|| alone(p, between));
                    (q, q)
                }
            });
        }
        // Its stretches in a row, broken where one is no edge.
        // Each with the side its last stretch is on.
        let mut runs: Vec<(Vec<P2>, Option<[P2; 2]>)> = vec![(Vec::new(), None)];
        let mut whole = path.closed;
        for (((w, ends), line), between) in path.points.windows(2).zip(at.windows(2)).zip(found).zip(&path.between) {
            let &[(_, a), (b, on)] = ends else { continue };
            let &[p, q] = w else { continue };
            if line.is_none() && crosses(grid(p), grid(q), between) {
                whole = false;
                runs.push((Vec::new(), None));
                continue;
            }
            if let Some((run, side)) = runs.last_mut() {
                run.extend([a, b, on]);
                *side = line.and_then(|(_, side)| side);
            }
        }
        let count = runs.len();
        for (i, (mut points, side)) in runs.into_iter().enumerate() {
            // The step to the next stretch goes with that one, where it is drawn.
            if i + 1 < count {
                points.pop();
            }
            points.dedup_by(|a, b| far(*a, *b) < 1e-9);
            // A ring ends where it starts, however its first corner was split.
            if whole
                && let (Some(first), Some(end)) = (points.first().copied(), points.last().copied())
                && far(first, end) > 1e-9
            {
                points.push(first);
            }
            if points.len() > 1 {
                placed.push((Line { points, key: path.key.clone(), closed: whole }, side));
            }
        }
    }
    joined(placed, gap)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Session;
    use crate::render::Prim;

    #[test]
    fn an_edge_the_pixels_break_is_one_line_and_two_edges_stay_two() {
        let on = |t: f64| P2(100.0 + 0.8 * t, 50.0 + 0.6 * t);
        let bit = |s: f64, t: f64, edge: (f64, f64), key: u8| {
            (Line { points: vec![on(s), on(t)], key, closed: false }, Some([on(edge.0), on(edge.1)]))
        };
        let beside = [P2(100.0, 51.0), P2(108.0, 57.0)];
        let bits = vec![
            // One edge in three bits, the last the other way round, and a bit of it too far on.
            bit(3.5, 3.0, (0.0, 8.0), 1),
            bit(0.0, 2.4, (0.0, 8.0), 1),
            bit(1.0, 2.0, (8.0, 0.0), 1),
            bit(7.0, 8.0, (0.0, 8.0), 1),
            // The next edge along, near it, and one drawn another way over both.
            bit(8.5, 12.0, (8.5, 12.0), 1),
            bit(3.4, 8.9, (3.4, 8.9), 2),
            (Line { points: beside.to_vec(), key: 1, closed: false }, None),
        ];
        let mut out: Vec<_> = joined(bits, 1.0).into_iter().map(|l| (l.key, l.points[0], l.points[1])).collect();
        out.sort_by(|x, y| far(x.1, on(0.0)).total_cmp(&far(y.1, on(0.0))));
        let want = [(1, on(0.0), on(3.5)), (1, beside[0], beside[1]), (2, on(3.4), on(8.9)), (1, on(7.0), on(8.0)), (1, on(8.5), on(12.0))];
        assert_eq!(out.len(), want.len(), "{out:?}");
        for (o, w) in out.iter().zip(want) {
            assert!(o.0 == w.0 && far(o.1, w.1) < 1e-9 && far(o.2, w.2) < 1e-9, "{out:?}");
        }
    }

    /// The lines the one view on the one sheet shows on screen, in the view's mm across and up.
    fn lines(s: &Session) -> Vec<Vec<P2>> {
        let sheet = s.model.elements.iter().find_map(|(id, e)| matches!(e, crate::model::Element::Sheet(_)).then_some(*id)).unwrap();
        let vp = s.model.elements.iter().find_map(|(id, e)| matches!(e, crate::model::Element::Viewport(_)).then_some(*id)).unwrap();
        let (view, (ox, oy)) = crate::sheet::frame(&s.model, vp).unwrap();
        let d = crate::sheet::draw_on_screen(&s.model, sheet, &mut Default::default()).unwrap();
        assert!(!d.prims.iter().any(|p| matches!(p, Prim::Image { .. })), "nothing on it is a picture");
        d.prims
            .iter()
            .zip(&d.owners)
            .filter(|(_, o)| **o == Some(vp))
            .filter_map(|(p, _)| match p {
                Prim::Line { pts, .. } => Some(pts.iter().map(|q| view.mm((q.0 - ox, q.1 - oy))).collect()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_gable_and_a_wall_in_front_lie_on_the_model_to_a_hundredth_of_a_pixel() {
        let mut s = Session::new();
        // A gable of an odd slope, whose corners lie between pixels, and a wall before it.
        s.script(
            r#"
            roof {"extrusion":{"line":[[0,0],[8000,0]],"profile":[[-513,37],[3007,2219],[8531,41]],"from":1000,"to":2700}}
            wall {"points": [[1013, 500], [3339, 500]], "height": 1777}
            section {"name":"Gable","start":[-900,-1000],"end":[8900,-1000]}
            sheet {"name":"Views","title_block":"none"}
            place {"sheet":"A101","view":"Gable","at":[210,150],"scale":50}
        "#,
        )
        .unwrap();
        let seen = lines(&s);
        // The section starts at x = -900, and a pixel is 10 mm at 1:50.
        let off = |at: &dyn Fn(P2) -> f64| seen.iter().flatten().map(|p| at(*p)).fold(f64::INFINITY, f64::min);
        for corner in [P2(1913.0, 0.0), P2(1913.0, 1777.0), P2(4239.0, 1777.0), P2(4239.0, 0.0)] {
            let near = off(&|p| far(p, corner));
            assert!(near < 0.1, "the wall's corner {corner:?} is {near} mm from the nearest point drawn: {seen:?}");
        }
        for x in [387.0, 3907.0, 9431.0] {
            let near = off(&|p| (p.0 - x).abs());
            assert!(near < 0.1, "the gable's {x} is {near} mm from the nearest point drawn: {seen:?}");
        }
        // Its slopes run as the roof does: 3520 across by 2182 up, and 5524 across by 2178 down.
        for slope in [2182.0 / 3520.0, -2178.0 / 5524.0] {
            let long = seen.iter().flat_map(|l| l.windows(2)).filter(|w| (w[1].0 - w[0].0).abs() > 1500.0);
            let near = long.map(|w| ((w[1].1 - w[0].1) / (w[1].0 - w[0].0) - slope).abs()).fold(f64::INFINITY, f64::min);
            assert!(near < 1e-4, "no long line slopes {slope}: {near} off, {seen:?}");
        }
    }

    #[test]
    fn a_strip_narrower_than_a_pixel_is_lines_along_it_and_no_teeth_across() {
        let mut s = Session::new();
        // A band 4 mm high in elevation, 0.4 px at 1:50.
        s.script(
            r#"
            family {"name":"Band","category":"generic","types":{"A":{}},"forms":[ {"profile":[[0,0],[3000,0],[3000,50],[0,50]],"to":1000}, {"profile":[[0,-40],[3000,-40],[3000,0],[0,0]],"from":500,"to":504}]}
            component {"family":"Band","at":[0,1000]}
            section {"name":"Strip","start":[-500,-1000],"end":[3500,-1000]}
            sheet {"name":"Views","title_block":"none"}
            place {"sheet":"A101","view":"Strip","at":[210,150],"scale":50}
        "#,
        )
        .unwrap();
        let seen = lines(&s);
        let across = seen.iter().flat_map(|l| l.windows(2)).filter(|w| {
            let (x, up) = ((w[0].0 + w[1].0) / 2.0, (w[1].1 - w[0].1).abs());
            (600.0..3400.0).contains(&x) && up > 0.5
        });
        assert_eq!(across.count(), 0, "{seen:?}");
    }
}
