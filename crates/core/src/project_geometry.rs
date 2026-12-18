//! What Cut Geometry and Uncut Geometry pick in a plan (T23), whether or not the component draws anything there: a family that
//! is only a void shows no forms and no symbols, so the tool picks through the voids' own outlines. For Cut, every component with
//! voids that cut a host ([`Model::placed_host_voids`]); for Uncut, the components a target's `void_cuts` names, each even while its
//! tie sleeps (its family's flag off), and one whose voids are gone by its placement point alone.

mod occupied;
pub(crate) use occupied::occupied;

use std::collections::BTreeMap;

use crate::geom::{self, P2};
use crate::model::{Element, Id, Model};
use crate::view3d::{P3, cross, sub};

/// A component the tool can pick: the outline in plan of its voids, as segments, and the point it is placed at, which picks it
/// too (and alone, where it has no voids left).
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub id: Id,
    pub edges: Vec<[P2; 2]>,
    pub anchor: P2,
}

/// What the second pick on `target` can take: with `uncut`, the components that cut it by Cut Geometry; else every
/// component with voids that cut a host and doesn't cut it yet. Whether Cut takes one is the command's to say.
pub fn cutters(m: &Model, target: Id, uncut: bool) -> Vec<Candidate> {
    let Some(cuts) = m.elements.get(target).and_then(Element::void_cuts) else { return Vec::new() };
    let ids: Vec<Id> = if uncut {
        cuts.iter().filter_map(|g| m.elements.id(*g)).collect()
    } else {
        m.elements
            .iter()
            .filter(|(id, e)| matches!(e, Element::Component(_)) && **id != target && !cuts.contains(&m.guid(**id)))
            .map(|(id, _)| *id)
            .collect()
    };
    ids.into_iter()
        .filter_map(|id| {
            let Some(Element::Component(c)) = m.elements.get(id) else { return None };
            let voids = m.placed_host_voids(c);
            if !uncut && voids.is_empty() {
                return None;
            }
            Some(Candidate { id, edges: voids.iter().flat_map(|v| outline(v)).collect(), anchor: c.at })
        })
        .collect()
}

/// The candidate nearest `at` within `tol` mm of one of its edges or its anchor.
pub fn pick(candidates: &[Candidate], at: P2, tol: f64) -> Option<Id> {
    candidates
        .iter()
        .map(|c| {
            let edge = c.edges.iter().map(|[a, b]| geom::dist_to_segment(at, *a, *b)).fold(f64::INFINITY, f64::min);
            (c.id, edge.min(at.dist(c.anchor)))
        })
        .filter(|(_, d)| *d <= tol)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(id, _)| id)
}

/// A point in plan to the hundredth of a millimetre, which an edge two triangles share is found by.
type Key = (i64, i64);

/// A void's outline in plan: the edges its upward faces don't share, which for a void standing straight up is its profile; for
/// one with no upward face (seen edge on), the hull of its corners.
fn outline(tris: &[[P3; 3]]) -> Vec<[P2; 2]> {
    let key = |p: P3| ((p[0] * 100.0).round() as i64, (p[1] * 100.0).round() as i64);
    let mut edges: BTreeMap<(Key, Key), (usize, [P2; 2])> = BTreeMap::new();
    for [a, b, c] in tris {
        let n = cross(sub(*b, *a), sub(*c, *a));
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if len <= 0.0 || n[2] < 0.5 * len {
            continue;
        }
        for (p, q) in [(a, b), (b, c), (c, a)] {
            let (kp, kq) = (key(*p), key(*q));
            let k = if kp <= kq { (kp, kq) } else { (kq, kp) };
            edges.entry(k).or_insert((0, [P2(p[0], p[1]), P2(q[0], q[1])])).0 += 1;
        }
    }
    let out: Vec<[P2; 2]> = edges.into_values().filter(|(n, _)| *n == 1).map(|(_, e)| e).collect();
    if !out.is_empty() {
        return out;
    }
    let hull = geom::hull(tris.iter().flatten().map(|p| P2(p[0], p[1])).collect());
    geom::ring_edges(&hull).map(|(a, b)| [a, b]).collect()
}

/// Subtract the live project tools in the target's local axes, preserving the origin, materials,
/// nested paths and the face tags of every surviving triangle. A shared family build is never edited.
pub(crate) fn cut_pieces(
    m: &Model,
    c: &crate::model::Component,
    own: &[crate::family::Piece],
) -> Result<Option<Vec<crate::family::Piece>>, String> {
    if c.void_cuts.is_empty() || own.is_empty() {
        return Ok(None);
    }
    let place = m.component_placement(c);
    let voids: Vec<Vec<[P3; 3]>> = m
        .explicit_voids(&c.void_cuts, true)
        .flat_map(|(_, v)| v)
        .map(|v| v.into_iter().map(|t| t.map(|p| place.local(p))).collect())
        .collect();
    if voids.is_empty() {
        return Ok(None);
    }
    let mut meter = crate::csg::Meter::default();
    let mut out = Vec::new();
    let mut changed = false;
    for piece in own {
        let mut result = piece.clone();
        if !voids.iter().any(|v| crate::view3d::boxes_overlap(&piece.tris, v)) {
            out.push(result);
            continue;
        }
        let Some(volume) = occupied(&piece.tris) else {
            out.push(result);
            continue;
        };
        if volume < 0.0 {
            for t in &mut result.tris {
                t.swap(1, 2);
            }
        }
        for v in &voids {
            if !crate::view3d::boxes_overlap(&result.tris, v) {
                continue;
            }
            // The walls of a project hole inherit the target material, with no authored family face key.
            let hole = vec![u32::MAX; v.len()];
            let (tris, tags) = crate::csg::subtract_tagged(&result.tris, &result.faces, v, &hole, &mut meter)?;
            if tris == result.tris {
                continue;
            }
            changed = true;
            result.faces = if piece.faces.is_empty() { Vec::new() } else { tags };
            result.caps = tris.len();
            result.round = false;
            (result.bottom, result.top) =
                tris.iter().flatten().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| (a.min(p[2]), b.max(p[2])));
            result.tris = tris;
        }
        if !result.tris.is_empty() {
            out.push(result);
        }
    }
    Ok(changed.then_some(out))
}
