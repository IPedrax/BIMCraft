//! Map the cutter skin to distance along the wall and depth between its physical faces.

use super::P3;
use crate::geom::{self, P2};
use crate::hosting::Placement;
use crate::model::{Id, Model, Opening, Wall};
use crate::view3d::{cross, dot, sub};
use crate::walls;

/// A plan triangle of a wall span, and the same three corners in the developed wall.
/// Its inner and outer edges keep their respective chord lengths. Adjacent spans agree
/// on their entire common cross-section, including where a rectangular jamb splits a facet.
struct Cell {
    plan: [P2; 3],
    developed: [P2; 3],
}

const BARY: [P2; 3] = [P2(0., 0.), P2(1., 0.), P2(0., 1.)];

fn interpolate(values: [f64; 3], p: P2) -> f64 {
    values[0] + (values[1] - values[0]) * p.0 + (values[2] - values[0]) * p.1
}

impl Cell {
    fn develop(&self, tri: &[P3; 3], out: &mut Vec<[P3; 3]>) {
        let [a, b, c] = self.plan;
        let determinant = (b - a).cross(c - a);
        if determinant <= 1e-9 {
            return;
        }
        let xy = tri.map(|p| P2(p[0], p[1]));
        let mut poly = BARY.to_vec();
        let normal = cross(sub(tri[1], tri[0]), sub(tri[2], tri[0]));
        for (p, q) in geom::ring_edges(&self.plan) {
            let dir = (q - p).unit();
            let side = xy.map(|v| {
                let d = dir.cross(v - p);
                if d.abs() < 1e-8 { 0.0 } else { d }
            });
            if side.iter().all(|d| *d < 0.0) {
                return;
            }
            // Each already-clipped prism has its own cap on a shared station. Keep
            // that cap in the cell on its occupied side instead of discarding it or
            // mapping it twice. The sign follows from the outward winding.
            if side.iter().all(|d| *d == 0.0) && dir.cross(P2(normal[0], normal[1])) >= 0.0 {
                return;
            }
            poly = geom::clip(&poly, |t| interpolate(side, t));
            if poly.len() < 3 {
                return;
            }
        }
        if geom::area(&poly).abs() < 1e-16 {
            return;
        }
        let [u, v, w] = self.developed;
        let mapped: Vec<_> = poly
            .iter()
            .map(|&t| {
                let p = xy[0] + (xy[1] - xy[0]) * t.0 + (xy[2] - xy[0]) * t.1;
                let d = u + (v - u) * ((p - a).cross(c - a) / determinant) + (w - u) * ((b - a).cross(p - a) / determinant);
                [d.0, d.1, interpolate(tri.map(|p| p[2]), t)]
            })
            .collect();
        for j in 2..mapped.len() {
            out.push([mapped[0], mapped[j - 1], mapped[j]]);
        }
    }
}

/// The placement and shape of the host used for both clipping and measuring an opening.
pub(super) struct WallDepth<'a> {
    model: &'a Model,
    id: Id,
    wall: &'a Wall,
    placement: Placement,
    index: std::sync::Arc<walls::Index>,
    axis: walls::Axis,
    depth: (f64, f64),
}

impl<'a> WallDepth<'a> {
    pub(super) fn of(m: &'a Model, opening: &Opening) -> Option<Self> {
        let id = m.elements.id(opening.host)?;
        let wall = m.wall(id)?;
        let axis = walls::Axis::of(wall);
        // A curved wall that leans has conical faces. Retain the nominal measurement until
        // its sloped facet geometry can be developed without flattening those faces.
        if axis.arc().is_some() && wall.slant != 0.0 {
            return None;
        }
        let placement = m.opening_cut_placement(opening)?;
        let sill = m.own_base(wall) + opening.sill;
        let (outer, inner) = walls::faces_at(m, wall, Some(sill));
        let shift = m.opening_origin(opening)[1] - walls::centre(m, wall) - walls::lean(m, wall, sill);
        let depth = if axis.arc().is_some() { (inner, outer) } else { (inner + shift, outer + shift) };
        let index = m.wall_index();
        Some(Self { model: m, id, wall, placement, index, axis, depth })
    }

    /// Express a model point in the cutter's axes. A slanted cutter rises along a sheared Z axis.
    fn local(&self, p: P3) -> P3 {
        let d = sub(p, self.placement.origin);
        let [across, through, rise] = self.placement.axes;
        let normal = [d[0] - rise[0] * d[2], d[1] - rise[1] * d[2], 0.0];
        [dot(normal, across), dot(normal, through), d[2]]
    }

    fn local_plan(&self, p: P2) -> P2 {
        let [x, y, _] = self.local([p.0, p.1, self.placement.origin[2]]);
        P2(x, y)
    }

    /// Restrict the cutters to the physical host before finding connected parts.
    pub(super) fn clip(&self, cutters: Vec<Vec<[P3; 3]>>, meter: &mut crate::csg::Meter) -> Option<Vec<Vec<[P3; 3]>>> {
        let (m, id, w, index) = (self.model, self.id, self.wall, Some(&*self.index));
        if self.axis.arc().is_none()
            && !walls::slant::lofted(m, id, index)
            && w.profile.is_empty()
            && w.attach_base.is_none()
            && w.attach_top.is_none()
            && walls::cap_heights(m, id, index).is_empty()
        {
            let at = |end| walls::cap_in(m, id, end, index).into_iter().map(|p| self.local_plan(p)).collect::<Vec<_>>();
            let (first, last) = (at(false), at(true));
            let (bottom, top) = (m.own_base(w) - self.placement.origin[2], m.own_top(w) - self.placement.origin[2]);
            let (lo, hi) = self.depth;
            let within_end = |p: P2, end: &[P2]| end.windows(2).all(|s| (s[1] - s[0]).cross(p - s[0]) <= 1e-8);
            let interior = cutters.iter().flatten().flatten().all(|p| {
                let plan = P2(p[0], p[1]);
                p[2] >= bottom && p[2] <= top && (lo..=hi).contains(&p[1]) && within_end(plan, &first) && within_end(plan, &last)
            });
            if interior {
                return Some(cutters);
            }
        }

        let cutter_bounds: Vec<_> = cutters.iter().map(|mesh| crate::csg::bounds(mesh)).collect();
        let mut result = Vec::new();
        for prism in crate::view3d::wall_envelope(m, id, index) {
            meter.spend(prism.len() + cutters.len()).ok()?;
            let prism: Vec<_> = prism.into_iter().map(|tri| tri.map(|p| self.local(p))).collect();
            let host_bounds = crate::csg::bounds(&prism);
            for (cutter, &bounds) in cutters.iter().zip(&cutter_bounds) {
                if crate::csg::bounds_miss(host_bounds, bounds) {
                    continue;
                }
                let clipped = crate::csg::intersect(cutter, &prism, meter).ok()?;
                result.extend(super::passages::shells(clipped, Some(meter))?);
            }
        }
        Some(result)
    }

    /// Develop a curved wall's facets and return the depths between which the clear section is measured.
    pub(super) fn prepare(&self, meshes: &mut [Vec<[P3; 3]>], meter: &mut crate::csg::Meter) -> Option<(f64, f64)> {
        if self.axis.arc().is_none() {
            return Some(self.depth);
        }
        let (inner, outer) = self.depth;
        let sides: Vec<_> = walls::envelope_sides(self.model, self.id, self.wall, Some(&*self.index))
            .into_iter()
            .map(|side| side.map(|p| self.local_plan(p)))
            .collect();
        let mut cells = Vec::new();
        let (mut inner_length, mut outer_length) = (0., 0.);
        for ends in sides.windows(2) {
            let [a, c] = ends[0];
            let [b, d] = ends[1];
            let da = P2(inner_length, inner);
            let dc = P2(outer_length, outer);
            inner_length += a.dist(b);
            outer_length += c.dist(d);
            let db = P2(inner_length, inner);
            let dd = P2(outer_length, outer);
            cells.push(Cell { plan: [a, b, d], developed: [da, db, dd] });
            cells.push(Cell { plan: [a, d, c], developed: [da, dd, dc] });
        }
        for mesh in meshes {
            let source = std::mem::take(mesh);
            for cell in &cells {
                meter.spend(source.len()).ok()?;
                for tri in &source {
                    cell.develop(tri, mesh);
                }
            }
        }
        Some(self.depth)
    }
}
