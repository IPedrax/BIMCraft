//! Which sides of a stair run along a wall, and where the handrails between its two sides stand.

use crate::geom::P2;
use crate::model::{Element, Id, Model, RailingMiddle, Side, Stair};

/// How far from a stair's edge a wall may stand and still be the wall beside it, mm.
const BESIDE: f64 = 150.0;
/// How much of a side runs along walls for it to be a wall's.
const MOST: f64 = 0.8;
/// How often a side is looked at, mm; and how high over the steps, the height a handrail is about at.
const EVERY: f64 = 100.0;
const HAND: f64 = 900.0;

/// Whether `side` of stair or ramp `host` runs along walls: most of its edge has one beside it, as high as a hand on a rail.
pub fn along_wall(m: &Model, host: Id, side: Side) -> bool {
    let Some(l) = m.elements.get(host).and_then(|e| crate::stairs::layout(m, e)) else { return false };
    let out = if side == Side::Left { 1.0 } else { -1.0 };
    let edge = crate::stairs::offset(&l.walk, out * l.width / 2.0);
    let near: Vec<(&crate::model::Wall, (f64, f64), (f64, f64))> = m
        .elements
        .values()
        .filter_map(|e| if let Element::Wall(w) = e { Some((w, crate::walls::faces(m, w), crate::walls::heights(m, w))) } else { None })
        .collect();
    let up = l.walk.iter().map(|q| q.1).fold(f64::MIN, f64::max);
    let beside = |p: P2, z: f64| {
        near.iter().any(|(w, faces, (base, top))| {
            // One that stops at the floor the stair climbs to is as high as it is asked to be.
            if z + HAND < *base || (z + HAND).min(up) > *top + 1.0 {
                return false;
            }
            let axis = crate::walls::Axis::of(w);
            let (s, off) = axis.project(p);
            let (low, high) = (faces.0.min(faces.1), faces.0.max(faces.1));
            let past = (low - off).max(off - high).max(0.0);
            past <= BESIDE && p.dist(axis.at(s, off)) <= BESIDE
        })
    };
    let (mut all, mut walled) = (0usize, 0usize);
    for w in edge.windows(2) {
        let &[(a, za), (b, zb)] = w else { continue };
        let n = (a.dist(b) / EVERY).ceil().clamp(1.0, 1000.0) as usize;
        for k in 0..n {
            let t = (k as f64 + 0.5) / n as f64;
            all += 1;
            walled += usize::from(beside(a + (b - a) * t, za + (zb - za) * t));
        }
    }
    all > 0 && walled as f64 >= MOST * all as f64
}

/// The handrails stair `st` is due between its two sides: `between` of them up each flight, as far from each other as from the
/// sides.
pub fn middles(m: &Model, st: &Stair, between: usize) -> Vec<RailingMiddle> {
    let Some(l) = crate::stairs::layout(m, &Element::Stair(st.clone())) else { return Vec::new() };
    let across = |k: usize| k as f64 / (between + 1) as f64;
    (0..l.runs.len()).flat_map(|flight| (1..=between).map(move |k| RailingMiddle { flight, across: across(k) })).collect()
}

/// The line of a handrail `at` between stair `st`'s sides, up its flight.
pub fn line(l: &crate::stairs::Layout, at: &RailingMiddle) -> Vec<(P2, f64)> {
    let Some(r) = l.runs.get(at.flight) else { return Vec::new() };
    let out = r.u.perp() * (r.width * (0.5 - at.across));
    vec![(r.start + out, r.z.0), (r.end() + out, r.z.1)]
}
