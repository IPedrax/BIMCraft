//! The smallest clear cross section of the passages that cross a hosted opening's wall.

mod passages;
mod wall_depth;

use crate::model::{Element, Model, Opening};
use crate::view3d::P3;

/// Millimetres. Boolean cuts can split a coplanar face a rounding error either side of its plane.
const SAME_DEPTH: f64 = 1e-7;

/// Area in mm² available through both wall faces. A recess that ends inside the host admits no light.
/// A project type, a family with no host void, or a failed mesh cut uses its nominal opening.
pub(crate) fn clear_area(m: &Model, e: &Element, o: &Opening) -> Option<f64> {
    let voids = m.opening_voids_local(e);
    if voids.is_empty() {
        return None;
    }
    let wall = wall_depth::WallDepth::of(m, o)?;
    let mut disjoint: Vec<Vec<[P3; 3]>> = Vec::new();
    let mut bounds = Vec::new();
    let mut meter = crate::csg::Meter::default();
    let mut cutters = Vec::new();
    for void in voids {
        cutters.extend(passages::shells(void, None)?);
    }
    for mut mesh in cutters {
        meter.spend(mesh.len() + disjoint.len()).ok()?;
        let mut extent = crate::csg::bounds(&mesh);
        for (other, &other_bounds) in disjoint.iter().zip(&bounds) {
            if !crate::csg::bounds_miss(extent, other_bounds) {
                mesh = crate::csg::subtract(&mesh, other, &mut meter).ok()?;
                if mesh.is_empty() {
                    break;
                }
                meter.spend(mesh.len()).ok()?;
                extent = crate::csg::bounds(&mesh);
            }
        }
        if !mesh.is_empty() {
            bounds.push(extent);
            disjoint.push(mesh);
        }
    }
    let mut disjoint = wall.clip(disjoint, &mut meter)?;
    let (low, high) = wall.prepare(&mut disjoint, &mut meter)?;
    passages::clear_section(&disjoint, low, high, &mut meter)
}

/// A change in the section-area polynomial at a mesh vertex. Between vertices the section's corners move linearly,
/// so its area at distance d from the previous vertex plane is area + slope·d + quadratic·d².
#[derive(Default)]
struct Change {
    at: f64,
    area: f64,
    slope: f64,
    quadratic: f64,
    shared: f64,
}

/// The cross section of a closed, outward-wound mesh equals the signed XZ area of its skin up to the section plane.
/// For a triangle with three different depths a < b < c, the fraction of its area up to y between a and b is
/// (y−a)² / ((b−a)(c−a)), by similar triangles. Between b and c the same rule applies to the remaining tip.
fn triangle_changes([p, q, r]: &[P3; 3], events: &mut Vec<Change>) {
    let area = ((q[0] - p[0]) * (r[2] - p[2]) - (q[2] - p[2]) * (r[0] - p[0])) / 2.0;
    if area == 0.0 {
        return;
    }
    let mut depths = [p[1], q[1], r[1]];
    depths.sort_by(f64::total_cmp);
    let [a, b, c] = depths;
    let span = c - a;
    if span < SAME_DEPTH {
        events.push(Change { at: a, area, ..Default::default() });
    } else if b - a < SAME_DEPTH {
        let bend = area / span.powi(2);
        events.push(Change { at: a, slope: 2.0 * area / span, quadratic: -bend, ..Default::default() });
        events.push(Change { at: c, quadratic: bend, ..Default::default() });
    } else if c - b < SAME_DEPTH {
        let bend = area / span.powi(2);
        events.push(Change { at: a, quadratic: bend, ..Default::default() });
        events.push(Change { at: c, slope: -2.0 * area / span, quadratic: -bend, ..Default::default() });
    } else {
        let lower = area / (span * (b - a));
        let upper = area / (span * (c - b));
        events.push(Change { at: a, quadratic: lower, ..Default::default() });
        events.push(Change { at: b, quadratic: -(lower + upper), ..Default::default() });
        events.push(Change { at: c, quadratic: upper, ..Default::default() });
    }
}

/// Sweep through the vertex depths once, testing both inside limits at discontinuities and any interior minimum.
/// Including the two wall faces as stations also detects an interval where no cutter passes through.
fn minimum_section<'a>(
    meshes: impl IntoIterator<Item = &'a Vec<[P3; 3]>>,
    junctions: impl IntoIterator<Item = (f64, f64)>,
    low: f64,
    high: f64,
) -> f64 {
    if high <= low {
        return 0.0;
    }
    let mut events = vec![Change { at: low, ..Default::default() }, Change { at: high, ..Default::default() }];
    events.extend(junctions.into_iter().map(|(at, shared)| Change { at, shared, ..Default::default() }));
    let (mut first, mut last) = (f64::INFINITY, f64::NEG_INFINITY);
    for triangle in meshes.into_iter().flatten() {
        for p in triangle {
            first = first.min(p[1]);
            last = last.max(p[1]);
        }
        triangle_changes(triangle, &mut events);
    }
    if first > low + SAME_DEPTH || last < high - SAME_DEPTH {
        return 0.0;
    }
    let face_tolerance = SAME_DEPTH.min((high - low) * 0.25);
    for change in &mut events {
        if (change.at - low).abs() < face_tolerance {
            change.at = low;
        } else if (change.at - high).abs() < face_tolerance {
            change.at = high;
        }
    }
    events.sort_by(|a, b| a.at.total_cmp(&b.at));
    let mut at = events[0].at;
    let (mut area, mut slope, mut quadratic) = (0.0, 0.0, 0.0);
    let mut minimum = f64::INFINITY;
    let mut events = events.into_iter().peekable();
    while let Some(mut change) = events.next() {
        let span = change.at - at;
        let mut closed = (-change.area).max(0.0);
        while let Some(next) = events.next_if(|next| (next.at - change.at).abs() < SAME_DEPTH) {
            closed += (-next.area).max(0.0);
            change.area += next.area;
            change.slope += next.slope;
            change.quadratic += next.quadratic;
            change.shared += next.shared;
        }
        let end = area + span * (slope + span * quadratic);
        if span > 0.0 && at >= low && change.at <= high {
            minimum = minimum.min(area).min(end);
            if quadratic > 0.0 {
                let turning = -slope / (2.0 * quadratic);
                if turning > 0.0 && turning < span {
                    minimum = minimum.min(area + turning * (slope + turning * quadratic));
                }
            }
        }
        if change.at > low + face_tolerance && change.at < high - face_tolerance && closed > 0.0 {
            // At a flat joint only the area continuing from the preceding section plus the
            // common area of the two end faces can carry light across the joint.
            minimum = minimum.min(end - closed + change.shared);
        }
        area = end + change.area;
        slope += 2.0 * quadratic * span + change.slope;
        quadratic += change.quadratic;
        at = change.at;
    }
    minimum.max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two disjoint square tapers narrow in opposite directions. Each section area varies quadratically and
    /// their sum is smallest between vertex planes, even though both end planes have the same area.
    #[test]
    fn the_smallest_section_can_lie_between_every_mesh_vertex_depth() {
        let taper = |x: f64, front: f64, back: f64| {
            let square = |y, w| [[x, y, 0.0], [x + w, y, 0.0], [x + w, y, w], [x, y, w]];
            let (a, b) = (square(-150.0, front), square(150.0, back));
            let mut tris = vec![[a[0], a[1], a[2]], [a[0], a[2], a[3]], [b[0], b[2], b[1]], [b[0], b[3], b[2]]];
            for i in 0..4 {
                let j = (i + 1) % 4;
                tris.extend([[a[i], b[j], a[j]], [a[i], b[i], b[j]]]);
            }
            tris
        };
        let geometry = [taper(0.0, 100.0, 300.0), taper(1000.0, 300.0, 100.0)];
        // At either face: 100² + 300². Halfway through, each square has 200 mm sides.
        assert!((minimum_section(&geometry, [], -150.0, 150.0) - 80_000.0).abs() < 1e-6);
    }
}
