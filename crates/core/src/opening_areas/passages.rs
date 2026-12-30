//! Identify clear passages before summing the sections of the cutters.

use super::*;
use crate::geom::{self, P2};
use crate::view3d::{cross, dot, sub};
use std::collections::HashMap;

type Mesh = Vec<[P3; 3]>;

/// A single extrusion can contain multiple islands. Neighbouring triangles of its closed
/// skin share an edge; meeting at one vertex alone does not open a passage.
pub(super) fn shells(mesh: Mesh, split_edges: Option<&mut crate::csg::Meter>) -> Option<Vec<Mesh>> {
    let mut edges: HashMap<_, Vec<usize>> = HashMap::new();
    for (i, tri) in mesh.iter().enumerate() {
        let keys = tri.map(|p| p.map(|v| (v * 1e7).round() as i64));
        for j in 0..3 {
            let (a, b) = (keys[j], keys[(j + 1) % 3]);
            if a != b {
                edges.entry((a.min(b), a.max(b))).or_default().push(i);
            }
        }
    }
    let mut adjacent = vec![Vec::new(); mesh.len()];
    for triangles in edges.values() {
        if let &[a, b] = triangles.as_slice() {
            adjacent[a].push(b);
            adjacent[b].push(a);
        }
    }
    if let Some(meter) = split_edges {
        // CSG can split just one side of a skin edge. Join the pieces along a
        // positive-length overlap while leaving corner-only contacts separate.
        let open: Vec<_> = edges
            .iter()
            .filter_map(|(&(p, q), adjacent)| {
                let &[i] = adjacent.as_slice() else { return None };
                let point = |k: [i64; 3]| k.map(|c| c as f64 / 1e7);
                Some((point(p), point(q), i))
            })
            .collect();
        for (i, &(p, q, a)) in open.iter().enumerate() {
            meter.spend(i).ok()?;
            let u = sub(q, p);
            let length = dot(u, u).sqrt();
            for &(r, s, b) in &open[..i] {
                if a == b {
                    continue;
                }
                let (r, s) = (sub(r, p), sub(s, p));
                let (v, w) = (cross(u, r), cross(u, s));
                if dot(v, v).max(dot(w, w)) > (length * SAME_DEPTH * 2.0).powi(2) {
                    continue;
                }
                let (r, s) = (dot(u, r) / length, dot(u, s) / length);
                if s.max(r).min(length) - r.min(s).max(0.0) > SAME_DEPTH {
                    adjacent[a].push(b);
                    adjacent[b].push(a);
                }
            }
        }
    }
    let components = groups(&adjacent);
    if components.len() == 1 {
        return Some(vec![mesh]);
    }
    Some(
        components
            .into_iter()
            .map(|mut group| {
                group.sort_unstable();
                group.into_iter().map(|i| mesh[i]).collect()
            })
            .collect(),
    )
}

fn groups(adjacent: &[Vec<usize>]) -> Vec<Vec<usize>> {
    let mut seen = vec![false; adjacent.len()];
    let mut result = Vec::new();
    for first in 0..seen.len() {
        if seen[first] {
            continue;
        }
        let mut stack = vec![first];
        let mut group = Vec::new();
        seen[first] = true;
        while let Some(i) = stack.pop() {
            group.push(i);
            for &next in &adjacent[i] {
                if !seen[next] {
                    seen[next] = true;
                    stack.push(next);
                }
            }
        }
        result.push(group);
    }
    result
}

enum SharedFace {
    Side,
    Junction { depth: f64, area: f64 },
}

/// The boolean subtraction partitions the cutter union into solids with disjoint interiors.
/// Two pieces communicate across a common face with positive area within the wall. This
/// includes cutters whose ends meet exactly, even if the two faces have different triangulations.
fn shared_face(a: &[P3; 3], b: &[P3; 3], low: f64, high: f64) -> Option<SharedFace> {
    let n = cross(sub(a[1], a[0]), sub(a[2], a[0]));
    let length = dot(n, n).sqrt();
    if length == 0.0
        || dot(n, cross(sub(b[1], b[0]), sub(b[2], b[0]))) >= 0.0
        || b.iter().any(|p| dot(n, sub(*p, a[0])).abs() > 1e-5 * length)
    {
        return None;
    }
    let k = if n[0].abs() >= n[1].abs().max(n[2].abs()) {
        0
    } else if n[1].abs() >= n[2].abs() {
        1
    } else {
        2
    };
    let project = |p: P3| P2(p[(k + 1) % 3], p[(k + 2) % 3]);
    let [a0, a1, a2] = a.map(project);
    let target = b.map(project);
    let winding = geom::area(&target).signum();
    let mut poly = vec![P2(0., 0.), P2(1., 0.), P2(0., 1.)];
    for (p, q) in geom::ring_edges(&target) {
        poly = geom::clip(&poly, |t| winding * (q - p).cross(a0 - p + (a1 - a0) * t.0 + (a2 - a0) * t.1));
        if poly.len() < 3 {
            return None;
        }
    }
    let depth = |p: P2| a[0][1] + (a[1][1] - a[0][1]) * p.0 + (a[2][1] - a[0][1]) * p.1;
    if poly.iter().all(|&p| depth(p) <= low + SAME_DEPTH) || poly.iter().all(|&p| depth(p) >= high - SAME_DEPTH) {
        return None;
    }
    let fraction = geom::area(&poly).abs();
    if fraction * length <= 1e-8 {
        return None;
    }
    if a.iter().chain(b).all(|p| (p[1] - a[0][1]).abs() < SAME_DEPTH) {
        Some(SharedFace::Junction { depth: a[0][1], area: fraction * n[1].abs() })
    } else {
        Some(SharedFace::Side)
    }
}

pub(super) fn clear_section(meshes: &[Mesh], low: f64, high: f64, meter: &mut crate::csg::Meter) -> Option<f64> {
    if meshes.len() <= 1 {
        return Some(minimum_section(meshes.iter(), [], low, high));
    }
    let mut adjacent = vec![Vec::new(); meshes.len()];
    let mut junctions = vec![Vec::new(); meshes.len()];
    let bounds: Vec<_> = meshes.iter().map(|mesh| crate::csg::bounds(mesh)).collect();
    for (i, a) in meshes.iter().enumerate() {
        meter.spend(i + a.len()).ok()?;
        for (j, b) in meshes[..i].iter().enumerate() {
            if crate::csg::bounds_miss(bounds[i], bounds[j]) {
                continue;
            }
            let mut joined = false;
            for ta in a {
                let at_station = ta.iter().all(|p| (p[1] - ta[0][1]).abs() < SAME_DEPTH);
                if joined && !at_station {
                    continue;
                }
                meter.spend(b.len()).ok()?;
                for tb in b {
                    if let Some(face) = shared_face(ta, tb, low, high) {
                        joined = true;
                        if let SharedFace::Junction { depth, area } = face {
                            junctions[i].push((depth, area));
                        } else if !at_station {
                            break;
                        }
                    }
                }
            }
            if joined {
                adjacent[i].push(j);
                adjacent[j].push(i);
            }
        }
    }
    let mut through = Vec::new();
    let mut through_junctions = Vec::new();
    for group in groups(&adjacent) {
        let parts = group.iter().map(|&i| &meshes[i]);
        let joins = group.iter().flat_map(|&i| junctions[i].iter().copied());
        if minimum_section(parts.clone(), joins.clone(), low, high) > 1e-6 {
            through.extend(parts);
            through_junctions.extend(joins);
        }
    }
    Some(minimum_section(through, through_junctions, low, high))
}
