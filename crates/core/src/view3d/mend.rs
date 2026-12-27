//! The flat faces of a solid that many cuts went through, made again from their outlines. A cut leaves a face in pieces, whose
//! sides meet others' part of the way: more triangles than the face has corners for, and lines between them where a view draws
//! an edge, since two triangles share a side only whole. What a face covers stays as it was: one that wouldn't is left alone.

use std::collections::HashMap;

use super::{P3, cross, dot, mul, sub, unit};
use crate::geom::{self, P2};

/// How near two corners are one, mm, and a corner is on a side.
const NEAR: f64 = 1e-3;
/// The most a face made again may differ in area, mm².
const OFF: f64 = 1.0;
/// The most sides times corners looked at for one face; one of more is left as it is.
const MOST: usize = 20_000_000;

/// The planes a solid's faces lie in and are cut by, each with a tag its faces carry (a curved surface's): two triangles of
/// one number are of one face, however often it was cut.
#[derive(Default)]
pub(super) struct Planes(Vec<(P3, f64, u32)>);

impl Planes {
    /// The number of the plane of `t`, turned out as it is, or in where `inward`; none of one with no area.
    pub(super) fn of(&mut self, t: &[P3; 3], tag: u32, inward: bool) -> u32 {
        let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
        let n = unit(if inward { mul(n, -1.0) } else { n });
        let w = dot(n, t[0]);
        let is = |(m, v, g): &(P3, f64, u32)| *g == tag && (0..3).all(|k| (m[k] - n[k]).abs() < 1e-6) && (v - w).abs() < NEAR;
        let at = self.0.iter().position(is).unwrap_or_else(|| {
            self.0.push((n, w, tag));
            self.0.len() - 1
        });
        at as u32
    }

    pub(super) fn tag(&self, k: u32) -> u32 {
        self.0.get(k as usize).map_or(0, |(_, _, tag)| *tag)
    }
}

/// `tris` with each face of theirs made again, `of` each the number of its plane in `planes`: and each one's number.
pub(super) fn mended(tris: Vec<[P3; 3]>, of: Vec<u32>, planes: &Planes) -> (Vec<[P3; 3]>, Vec<u32>) {
    let mut faces: std::collections::BTreeMap<u32, Vec<[P3; 3]>> = Default::default();
    for (t, k) in tris.into_iter().zip(of) {
        faces.entry(k).or_default().push(t);
    }
    let mut out = (Vec::new(), Vec::new());
    for (k, own) in faces {
        let made = planes.0.get(k as usize).and_then(|(n, ..)| again(&own, *n)).unwrap_or(own);
        out.1.extend(std::iter::repeat_n(k, made.len()));
        out.0.extend(made);
    }
    out
}

/// The face that `tris`, all of one plane of normal `n`, make together, in as few triangles as its outline takes.
fn again(tris: &[[P3; 3]], n: P3) -> Option<Vec<[P3; 3]>> {
    if tris.len() < 3 {
        return None;
    }
    let across = if n[0].abs() < 0.6 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    let x = unit(cross(across, n));
    let y = cross(n, x);
    let origin = tris.first()?[0];
    let flat = |p: P3| P2(dot(sub(p, origin), x), dot(sub(p, origin), y));
    // Its corners, those as good as one made one.
    let mut corners: Vec<(P2, P3)> = Vec::new();
    let mut cells: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    let mut corner = |p: P3| {
        let q = flat(p);
        let (cx, cy) = ((q.0 / NEAR).floor() as i64, (q.1 / NEAR).floor() as i64);
        let near = (-1..=1).flat_map(|dx| (-1..=1).map(move |dy| (cx + dx, cy + dy)));
        let known = near.filter_map(|c| cells.get(&c)).flatten().find(|i| corners.get(**i).is_some_and(|(c, _)| c.dist(q) < NEAR));
        known.copied().unwrap_or_else(|| {
            corners.push((q, p));
            cells.entry((cx, cy)).or_default().push(corners.len() - 1);
            corners.len() - 1
        })
    };
    let made: Vec<[usize; 3]> = tris.iter().map(|t| t.map(&mut corner)).collect();
    let at = |i: usize| corners.get(i).map(|c| c.0).unwrap_or_default();
    if made.len() * 3 * corners.len() > MOST {
        return None;
    }
    // Each side as the steps from corner to corner along it: those walked both ways are inside the face.
    let mut steps: std::collections::BTreeMap<(usize, usize), i32> = Default::default();
    for [a, b, c] in made {
        for (a, b) in [(a, b), (b, c), (c, a)] {
            if a == b {
                continue;
            }
            let (p, q) = (at(a), at(b));
            let (lo, hi) = (P2(p.0.min(q.0) - NEAR, p.1.min(q.1) - NEAR), P2(p.0.max(q.0) + NEAR, p.1.max(q.1) + NEAR));
            let mut on: Vec<(f64, usize)> = corners
                .iter()
                .enumerate()
                .filter(|(i, (r, _))| {
                    *i != a && *i != b && r.0 >= lo.0 && r.0 <= hi.0 && r.1 >= lo.1 && r.1 <= hi.1 && geom::dist_to_segment(*r, p, q) < NEAR
                })
                .map(|(i, (r, _))| (geom::param_on_segment(*r, p, q), i))
                .collect();
            on.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut from = a;
            for to in on.into_iter().map(|(_, i)| i).chain([b]) {
                let (key, way) = if from < to { ((from, to), 1) } else { ((to, from), -1) };
                *steps.entry(key).or_default() += way;
                from = to;
            }
        }
    }
    let mut next: std::collections::BTreeMap<usize, Vec<usize>> = Default::default();
    for ((a, b), n) in steps {
        match n {
            0 => {}
            1 => next.entry(a).or_default().push(b),
            -1 => next.entry(b).or_default().push(a),
            // Two of its triangles lie over each other: no face to outline.
            _ => return None,
        }
    }
    // Walked into loops, each closed as soon as it comes back to a corner it was at, so none touches itself.
    let mut loops: Vec<Vec<usize>> = Vec::new();
    while let Some(first) = next.iter().find(|(_, to)| !to.is_empty()).map(|(a, _)| *a) {
        let mut walk = vec![first];
        while let Some(to) = walk.last().and_then(|here| next.get_mut(here)).and_then(Vec::pop) {
            match walk.iter().position(|i| *i == to) {
                Some(k) => {
                    loops.push(walk.split_off(k));
                    walk.push(to);
                }
                None => walk.push(to),
            }
        }
        if walk.len() > 1 {
            return None;
        }
    }
    let loops: Vec<Vec<usize>> = loops.into_iter().map(|l| turning(&l, at)).filter(|l| l.len() >= 3).collect();
    let ring = |l: &[usize]| l.iter().map(|i| at(*i)).collect::<Vec<P2>>();
    let (outer, holes): (Vec<_>, Vec<_>) = loops.into_iter().partition(|l| geom::area(&ring(l)) > 0.0);
    // Each hole in the smallest outline round it.
    let mut faces: Vec<(Vec<usize>, Vec<Vec<usize>>)> = outer.into_iter().map(|l| (l, Vec::new())).collect();
    faces.sort_by(|a, b| geom::area(&ring(&a.0)).total_cmp(&geom::area(&ring(&b.0))));
    for h in holes {
        let r = ring(&h);
        let inside = P2(r.iter().map(|p| p.0).sum::<f64>() / r.len() as f64, r.iter().map(|p| p.1).sum::<f64>() / r.len() as f64);
        faces.iter_mut().find(|(o, _)| geom::contains(&ring(o), inside))?.1.push(h);
    }
    let mut out: Vec<[P3; 3]> = Vec::new();
    let mut lift = |abc: [Option<usize>; 3]| {
        let [Some(a), Some(b), Some(c)] = abc.map(|i| i.and_then(|i| corners.get(i)).map(|c| c.1)) else { return false };
        out.push([a, b, c]);
        true
    };
    for (o, holes) in &faces {
        let outline = ring(o);
        let fine = if holes.is_empty() {
            geom::triangulate(&outline).into_iter().all(|t| lift(t.map(|i| o.get(i).copied())))
        } else {
            let rings: Vec<Vec<P2>> = holes.iter().map(|h| ring(h)).collect();
            let net = crate::triangulation::constrained(&outline, &rings, &[], &[]).ok()?;
            // Its points are to its grid: each is the corner it was made of.
            let all: Vec<usize> = o.iter().chain(holes.iter().flatten()).copied().collect();
            let back: Vec<Option<usize>> = net
                .points
                .iter()
                .map(|p| all.iter().copied().min_by(|a, b| at(*a).dist(*p).total_cmp(&at(*b).dist(*p))).filter(|i| at(*i).dist(*p) < 0.02))
                .collect();
            net.triangles.iter().all(|t| lift(t.map(|i| back.get(i).copied().flatten())))
        };
        if !fine {
            return None;
        }
    }
    let area = |ts: &[[P3; 3]]| ts.iter().map(|[a, b, c]| dot(n, cross(sub(*b, *a), sub(*c, *a))) / 2.0).sum::<f64>();
    // Not one turned over, and as much as there was.
    let right = out.iter().all(|t| area(std::slice::from_ref(t)) > -1e-6) && (area(&out) - area(tris)).abs() < OFF;
    (right && out.len() < tris.len().max(3)).then_some(out)
}

/// `ring` without the corners it doesn't turn at.
fn turning(ring: &[usize], at: impl Fn(usize) -> P2) -> Vec<usize> {
    let mut out: Vec<usize> = Vec::with_capacity(ring.len());
    for (k, &i) in ring.iter().enumerate() {
        let last = out.last().or(ring.last()).copied().unwrap_or(i);
        let next = ring.get((k + 1) % ring.len()).copied().unwrap_or(i);
        if geom::dist_to_segment(at(i), at(last), at(next)) >= NEAR {
            out.push(i);
        }
    }
    // The first was measured from the last of all, which may have gone.
    if let [first, second, .., last] = out[..]
        && geom::dist_to_segment(at(first), at(last), at(second)) < NEAR
    {
        out.remove(0);
    }
    out
}
