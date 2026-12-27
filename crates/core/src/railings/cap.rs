//! The caps a rail that runs over its posts widens to: over each post the rail is level on, its own section turned about the
//! post, so the cap is the rail's shape all round and as deep as it is.

use std::sync::Arc;

use super::uprights::{Upright, whole};
use super::{Line, Section, path};
use crate::family;
use crate::geom::{self, P2};
use crate::model::{Model, PartShape, RailPart};
use crate::view3d::P3;

/// How many sides a cap has round its post.
const SIDES: usize = 32;

/// `places` along a line `len` long, those of a run of them nearer to each other than a cap `wide` made one at its middle, or at
/// the line's end where it reaches that.
pub(super) fn shared(places: Vec<f64>, wide: f64, len: f64) -> Vec<f64> {
    let mut runs: Vec<(f64, f64)> = Vec::with_capacity(places.len());
    for s in places {
        match runs.last_mut() {
            Some(run) if s - run.1 < wide => run.1 = s,
            _ => runs.push((s, s)),
        }
    }
    runs.into_iter()
        .map(|(a, b)| match (a, b) {
            (a, _) if a < 1.0 => a,
            (_, b) if b > len - 1.0 => b,
            (a, b) => (a + b) / 2.0,
        })
        .collect()
}

/// `line` with each end of it that has a post (`posts`: how far along they are) level over the rail's cap there: as high as
/// the line is where the cap, and the easing past it where the rail is `curved`, ends. One that steps or turns nearer than that
/// stays as it is.
pub(super) fn level_ends(line: &Line, r: &RailPart, curved: &dyn Fn(f64) -> bool, posts: &[f64]) -> Vec<(P2, f64)> {
    let len = line.length();
    let mut pts = line.pts.clone();
    for end in [false, true] {
        let here = if end { len } else { 0.0 };
        if !posts.iter().any(|s| (s - here).abs() < 1.0) {
            continue;
        }
        let at = |d: f64| if end { len - d } else { d };
        // How steep it is there, and how far back its bend starts.
        let near = r.cap / 2.0;
        let (Some((_, za, ua)), Some((_, zb, ub))) = (line.point(at(0.0)), line.point(at(near))) else { continue };
        let slope = (zb - za).abs() / near.max(1e-9);
        // Its centre bends off the line its top is measured from, by half its depth.
        let bend = if curved(here) { path::fittings(r).0 } else { r.bend } + super::rail_depth(r) / 2.0;
        let flat = near + bend * (slope.atan() / 2.0).tan();
        let Some((q, z, uc)) = line.point(at(flat)) else { continue };
        let straight = ua.dot(ub) > 0.9998 && ua.dot(uc) > 0.9998 && ((z - za).abs() - slope * flat).abs() < 1.0;
        if slope < 1e-3 || flat > len / 3.0 || !straight {
            continue;
        }
        if end {
            pts.retain(|(p, _)| (*p - q).dot(ua) < -1e-6 || p.dist(q) > flat + 1.0);
            pts.extend([(q, z), (line.pts.last().map_or(q, |p| p.0), z)]);
        } else {
            pts.retain(|(p, _)| (*p - q).dot(ua) > 1e-6 || p.dist(q) > flat + 1.0);
            pts.splice(0..0, [(line.pts.first().map_or(q, |p| p.0), z), (q, z)]);
        }
    }
    pts
}

/// Where a cap `wide` over a post at `c` sits on a rail's centre lines `pieces`, the line going `u` there: which piece it is
/// on, and how high; none where the rail is not level over the post, as in the middle of a flight.
pub(super) fn seat(pieces: &[Vec<P3>], c: P2, u: P2, wide: f64) -> Option<(usize, f64)> {
    let off = |path: &Vec<P3>| {
        let near = |w: &[P3]| match w {
            [a, b, ..] => geom::dist_to_segment(c, P2(a[0], a[1]), P2(b[0], b[1])),
            _ => f64::MAX,
        };
        path.windows(2).map(near).fold(f64::MAX, f64::min)
    };
    let (k, path) = pieces.iter().enumerate().min_by(|a, b| off(a.1).total_cmp(&off(b.1)))?;
    let z = path::height_at(path, c, 0.0)?;
    let level = [-0.45, 0.45].into_iter().all(|k| path::height_at(path, c + u * (wide * k), 0.0).is_some_and(|q| (q - z).abs() < 1.0));
    level.then_some((k, z))
}

/// The cap of rail `r` over a post, its middle at `at` (the rail's centre there), `along` the way the railing goes. Kept with
/// the model's other family shapes, so one is built for a rail however many posts it runs over.
pub(super) fn over(m: &Model, r: &RailPart, section: Option<&Section>, at: P3, along: P2) -> Vec<(Upright, String)> {
    let round = r.shape == PartShape::Circle;
    let d = super::rail_depth(r);
    let of = r.profile.clone().filter(|_| section.is_some()).unwrap_or_default();
    let key = (of.family.clone(), of.type_name.clone(), false, format!("cap {} {round} {} {d}", r.cap, r.width));
    let shape = m.derived.shape(&m.families, &key, || {
        let ring = match section {
            // Its largest outline: a loop beside it is no part of what goes round the post.
            Some(s) => s.rings.iter().max_by(|a, b| area(a).total_cmp(&area(b))).cloned().unwrap_or_default(),
            None if round => path::circle(r.width / 2.0),
            None => path::rectangle(r.width, d),
        };
        turned(&ring, r.cap / 2.0).into_iter().collect()
    });
    if shape.pieces().is_empty() {
        return Vec::new();
    }
    whole(&of, at, along, d, &Arc::clone(&shape.shared()))
}

fn area(ring: &[(f64, f64)]) -> f64 {
    geom::area(&ring.iter().map(|&(x, y)| P2(x, y)).collect::<Vec<_>>()).abs()
}

/// The right half of `ring` (across, up), moved out so it reaches `radius` and turned round the upright axis: flat between
/// the axis and where the half starts.
fn turned(ring: &[(f64, f64)], radius: f64) -> Option<family::Piece> {
    // About its own middle, wherever it is drawn.
    let (left, right) = ring.iter().fold((f64::MAX, f64::MIN), |(lo, hi), q| (lo.min(q.0), hi.max(q.0)));
    let (middle, wide) = ((left + right) / 2.0, (right - left) / 2.0);
    let ring: Vec<(f64, f64)> = ring.iter().map(|q| (q.0 - middle, q.1)).collect();
    if ring.len() < 3 || wide <= 1e-6 || radius < wide - 1e-6 {
        return None;
    }
    // Cut on the axis, then moved out: the cut's two ends go on to the axis.
    let mut half: Vec<(f64, f64)> = Vec::with_capacity(ring.len() + 4);
    for (i, &a) in ring.iter().enumerate() {
        let b = ring.get((i + 1) % ring.len()).copied()?;
        if a.0 >= 0.0 {
            half.push(a);
        }
        if (a.0 < 0.0) != (b.0 < 0.0) && (b.0 - a.0).abs() > 1e-12 {
            half.push((0.0, a.1 + (b.1 - a.1) * (0.0 - a.0) / (b.0 - a.0)));
        }
    }
    half.dedup_by(|a, b| (a.0 - b.0).hypot(a.1 - b.1) < 1e-6);
    // Counterclockwise, so its faces look out.
    if half.iter().zip(half.iter().cycle().skip(1)).map(|(a, b)| a.0 * b.1 - a.1 * b.0).sum::<f64>() < 0.0 {
        half.reverse();
    }
    let out = radius - wide;
    let mut points: Vec<(f64, f64)> = Vec::with_capacity(half.len() + 2);
    for (i, &a) in half.iter().enumerate() {
        let b = half.get((i + 1) % half.len()).copied()?;
        points.push((a.0 + out, a.1));
        // Along the axis: in to it and back out.
        if a.0 <= 1e-9 && b.0 <= 1e-9 && out > 1e-9 {
            points.extend([(0.0, a.1), (0.0, b.1)]);
        }
    }
    let at = |(x, y): (f64, f64), k: usize| -> P3 {
        let t = std::f64::consts::TAU * (k % SIDES) as f64 / SIDES as f64;
        [x * t.cos(), x * t.sin(), y]
    };
    let mut tris: Vec<[P3; 3]> = Vec::with_capacity(points.len() * SIDES * 2);
    for (i, &a) in points.iter().enumerate() {
        let b = points.get((i + 1) % points.len()).copied()?;
        for k in 0..SIDES {
            let (a0, b0, a1, b1) = (at(a, k), at(b, k), at(a, k + 1), at(b, k + 1));
            // A corner on the axis stays put as it turns, which leaves a side with no area.
            for t in [[a0, b1, b0], [a0, a1, b1]] {
                if t[0] != t[1] && t[1] != t[2] && t[0] != t[2] {
                    tris.push(t);
                }
            }
        }
    }
    let (bottom, top) = points.iter().fold((f64::MAX, f64::MIN), |(lo, hi), q| (lo.min(q.1), hi.max(q.1)));
    Some(family::Piece {
        caps: tris.len(),
        tris,
        outline: (0..SIDES).map(|k| at((radius, 0.0), k)).map(|q| P2(q[0], q[1])).collect(),
        holes: Vec::new(),
        bottom,
        top,
        material: String::new(),
        // Its sides are told smooth from sharp by their own slopes, as a turned family form's.
        round: false,
        vis: None,
        sub: None,
        nested: Vec::new(),
        faces: Vec::new(),
        keys: Vec::new(),
        paint: Vec::new(),
        form: Default::default(),
        path: Vec::new(),
    })
}
