//! Extrusion voids that can be included in the body's profile before sweeping.

use super::faces::FormFace;
use super::kernel::{Mesh, MeshCutter, cut_key};
use super::{Expr, Family, Form, Frame, Node, Val, forms::FormKind, number, rings, sweep};
use crate::csg;
use crate::geom::{self, P2, Region};
use crate::view3d::{P3, cross, dot, sub};
use std::collections::{BTreeMap, HashMap};

/// Bound the rim comparisons and triangulation independently from mesh subtraction.
const MAX_CHECKS: usize = 40_000_000;
/// Allow the rounding of points on the same plane, in millimetres.
const END_TOL: f64 = 1e-6;

struct Extrusion {
    regions: Vec<Region>,
    edges: Vec<Vec<FormFace>>,
    frame: Frame,
    from: f64,
    to: f64,
}

struct Hole {
    ring: Vec<P2>,
    edges: Vec<FormFace>,
}

fn plain(form: &Form) -> bool {
    form.mesh.is_empty() && form.kind() == FormKind::Extrusion
}

pub(super) struct Profiles<'a, 'r> {
    family: &'a Family,
    values: &'r BTreeMap<String, Val>,
    read: &'r mut HashMap<&'a str, Result<Node, String>>,
    cached: HashMap<usize, Option<Extrusion>>,
    checks: usize,
}

impl<'a, 'r> Profiles<'a, 'r> {
    pub(super) fn new(family: &'a Family, values: &'r BTreeMap<String, Val>, read: &'r mut HashMap<&'a str, Result<Node, String>>) -> Self {
        Self { family, values, read, cached: HashMap::new(), checks: budget() }
    }

    fn profile(&mut self, i: usize) -> Option<&Extrusion> {
        self.cached
            .entry(i)
            .or_insert_with(|| {
                let form = self.family.forms.get(i).filter(|f| plain(f))?;
                let mut num = |e: &'a Expr| number(e, self.values, self.read);
                let frame = self.family.frame(&form.host).ok()?;
                let (from, to) = (num(&form.from).ok()?, num(&form.to).ok()?);
                let (regions, edges) = form.loops_tagged(&mut num).ok()?;
                Some(Extrusion { regions, edges, frame, from, to })
            })
            .as_ref()
    }

    /// The authored extrusion island that made one solid, before local cuts or array placement.
    pub(super) fn region(&mut self, (i, nth): (usize, usize)) -> Option<(&Region, Frame, [f64; 2])> {
        let profile = self.profile(i)?;
        Some((profile.regions.get(nth)?, profile.frame, [profile.from, profile.to]))
    }

    fn spend(&mut self, work: usize) -> Option<()> {
        self.checks = self.checks.saturating_sub(work);
        (self.checks > 0).then_some(())
    }

    /// Every void that can reach the body must pass through it and leave an independent hole. The body is one of its form's
    /// solids, `nth`, which is swept from that region of the form's sketch alone ([`Family::extruded`]).
    /// Returning None keeps the original meshes for the ordered subtraction pass.
    pub(super) fn mesh<'c>(
        &mut self,
        (i, nth): (usize, usize),
        body: &[[P3; 3]],
        cutters: impl Iterator<Item = (usize, &'c MeshCutter)>,
    ) -> Option<Mesh> {
        if self.checks == 0 || !plain(self.family.forms.get(i)?) || body.len() > csg::MAX_TRIANGLES {
            return None;
        }
        self.spend(body.len())?;
        let bounds = csg::bounds(body);
        let mut cutters =
            cutters.filter(|(_, cutter)| cutter.tris.len() > csg::MAX_TRIANGLES || !csg::bounds_miss(bounds, cutter.bounds)).peekable();
        cutters.peek()?;
        let body = self.profile(i)?;
        let mut region = body.regions.get(nth)?.clone();
        let first = rings(&body.regions[..nth]).count();
        let mut edges: Vec<_> = body.edges.iter().skip(first).take(1 + region.holes.len()).cloned().collect();
        let (frame, from, to) = (body.frame, body.from, body.to);
        let mut points: usize = rings(std::slice::from_ref(&region)).map(Vec::len).sum();
        let mut drilled = false;
        for (i, cutter) in cutters {
            if cutter.tris.len() > csg::MAX_TRIANGLES {
                return None;
            }
            self.spend(cutter.tris.len())?;
            let by = self.family.forms[i].guid;
            let void = self.profile(i)?;
            let holes = void.through(&frame, from, to)?;
            for Hole { ring, edges: sides } in holes {
                // Both containment and boundary comparisons scale with the product of the ring sizes.
                self.spend(points.saturating_mul(ring.len()))?;
                points += ring.len();
                let outer = &region.outer;
                if rings_meet(outer, &ring) {
                    return None;
                }
                if !geom::contains(outer, ring[0]) {
                    // Round the whole body, it is cut; clear of it, it is another solid's hole.
                    if geom::contains(&ring, outer[0]) {
                        return None;
                    }
                    continue;
                }
                if region.holes.iter().any(|h| geom::contains(h, ring[0]) || geom::contains(&ring, h[0]) || rings_meet(h, &ring)) {
                    return None;
                }
                region.holes.push(ring);
                edges.push(sides.iter().map(|face| cut_key(by, face)).collect());
                drilled = true;
            }
        }
        if !drilled {
            return None;
        }
        self.spend(points.saturating_mul(points))?;
        let mesh = sweep(std::slice::from_ref(&region), &edges, from, to, &frame).ok()?;
        // Caps can merge or split edges when corners project close together. Use mesh subtraction
        // if the resulting cap edges cannot join the swept walls.
        (mesh.tris.len() <= csg::MAX_TRIANGLES && watertight(&mesh.tris)).then_some(mesh)
    }
}

impl Extrusion {
    /// The void's outlines in the body's plane, when both ends clear the body's caps.
    fn through(&self, frame: &Frame, from: f64, to: f64) -> Option<Vec<Hole>> {
        let along = dot(frame.z, self.frame.z);
        let tilt = cross(frame.z, self.frame.z);
        let sine = dot(tilt, tilt).sqrt();
        if sine > 1e-12 || sine * self.from.abs().max(self.to.abs()) > END_TOL || self.regions.iter().any(|r| !r.holes.is_empty()) {
            return None;
        }
        let (a, b) = (along * self.from, along * self.to);
        self.regions
            .iter()
            .zip(&self.edges)
            .map(|(region, edges)| {
                let mut ring = Vec::with_capacity(region.outer.len());
                for &p in &region.outer {
                    let (p, z) = frame.local(self.frame.point(p, 0.0));
                    if z + a.min(b) > from + END_TOL || z + a.max(b) < to - END_TOL {
                        return None;
                    }
                    ring.push(p);
                }
                let mut edges = edges.clone();
                if geom::area(&ring) > 0.0 {
                    ring.reverse();
                    // Keys index the edge starting at each vertex. Reversing the vertices shifts those indices by one.
                    edges.reverse();
                    edges.rotate_left(1);
                }
                Some(Hole { ring, edges })
            })
            .collect()
    }
}

/// Where two boundaries cross or are close enough for the cap triangulator to join them.
fn rings_meet(a: &[P2], b: &[P2]) -> bool {
    use crate::model::TOL;
    geom::ring_edges(a).any(|(p, q)| {
        geom::ring_edges(b).any(|(r, s)| {
            geom::crossing(p, q, r, s).is_some()
                || geom::dist_to_segment(p, r, s) <= TOL
                || geom::dist_to_segment(q, r, s) <= TOL
                || geom::dist_to_segment(r, p, q) <= TOL
                || geom::dist_to_segment(s, p, q) <= TOL
        })
    })
}

/// Every edge must be shared by two triangles, facing opposite ways.
pub(super) fn watertight(tris: &[[P3; 3]]) -> bool {
    let point = |p: P3| p.map(|x| (x + 0.0).to_bits());
    let mut edges = HashMap::new();
    for &[a, b, c] in tris {
        if cross(sub(b, a), sub(c, a)) == [0.0; 3] {
            return false;
        }
        let [a, b, c] = [a, b, c].map(point);
        for (a, b) in [(a, b), (b, c), (c, a)] {
            if edges.insert((a, b), ()).is_some() {
                return false;
            }
        }
    }
    !tris.is_empty() && edges.keys().all(|&(a, b)| edges.contains_key(&(b, a)))
}

#[cfg(not(test))]
fn budget() -> usize {
    MAX_CHECKS
}

#[cfg(test)]
thread_local! {
    static CHECKS: std::cell::Cell<usize> = const { std::cell::Cell::new(MAX_CHECKS) };
}

#[cfg(test)]
fn budget() -> usize {
    CHECKS.get()
}

#[cfg(test)]
pub(crate) fn with_budget<T>(checks: usize, f: impl FnOnce() -> T) -> T {
    struct Restore(usize);
    impl Drop for Restore {
        fn drop(&mut self) {
            CHECKS.set(self.0);
        }
    }

    let _restore = Restore(CHECKS.replace(checks));
    f()
}
