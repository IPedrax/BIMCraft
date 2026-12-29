//! The ground under a point: the tops of the project's toposolids and their sub-divisions held once, and asked how high
//! they stand at a point in plan and which way they fall there ([the site](../../../../docs/areas/site.md#ground-height)).
//! What stands on the ground reads it here: scattered components, a retaining wall, and `ground_at` for agents.

use serde_json::{Value, json};

use crate::commands::{absent, bad, hundredth, id_opt, only, point_opt, points};
use crate::engine::Session;
use crate::geom::P2;
use crate::model::{Element, Id, MAX_POINTS, Model, TOL};
use crate::site::topo;
use crate::walls::Plane;

/// The tops of some toposolids, each with its box in plan, ready to be asked about many points.
pub struct Ground {
    tops: Vec<(Id, [P2; 2], super::pieces::Top)>,
    /// Toposurfaces, each with what is kept of it: read where a reading is asked ([`Ground::read`]), never stood on.
    surfaces: Vec<(Id, std::sync::Arc<crate::site::toposurface::Kept>)>,
}

/// How far round a place its pieces are looked for, mm: past what a point on an edge may be off it ([`in_convex`]).
const NEAR: f64 = 10.0;

/// Whether `q` is in convex `ring`, on its edge too: on the same side of every edge, whichever way round it runs.
pub(crate) fn in_convex(ring: &[P2], q: P2) -> bool {
    let n = ring.len();
    if n < 3 {
        return false;
    }
    let (mut left, mut right) = (false, false);
    for i in 0..n {
        let (Some(a), Some(b)) = (ring.get(i), ring.get((i + 1) % n)) else { return false };
        let side = (b.0 - a.0) * (q.1 - a.1) - (b.1 - a.1) * (q.0 - a.0);
        // A hair's allowance, by the edge's length, so a point on an edge two pieces share is in one of them.
        let slack = TOL * ((b.0 - a.0).hypot(b.1 - a.1)).max(1.0);
        left |= side > slack;
        right |= side < -slack;
    }
    !(left && right)
}

impl Ground {
    /// The ground of `m`: every toposolid's top and every sub-division's, or with `only`, that toposolid's (with its
    /// sub-divisions when it is a ground of its own).
    pub fn of(m: &Model, only: Option<Id>) -> Ground {
        let look = m.lookup();
        let host = only.map(|id| m.guid(id));
        let mut tops = Vec::new();
        for id in look.rare("toposolid") {
            let Some(Element::Toposolid(t)) = m.elements.get(id) else { continue };
            if only.is_some_and(|o| o != id) && (host.is_none() || t.host != host) {
                continue;
            }
            let pieces = topo::top(m, t);
            let (mut lo, mut hi) = (P2(f64::INFINITY, f64::INFINITY), P2(f64::NEG_INFINITY, f64::NEG_INFINITY));
            for q in pieces.iter().flat_map(|(ring, _)| ring.iter()) {
                lo = P2(lo.0.min(q.0), lo.1.min(q.1));
                hi = P2(hi.0.max(q.0), hi.1.max(q.1));
            }
            if !pieces.is_empty() {
                tops.push((id, [lo, hi], pieces));
            }
        }
        Ground { tops, surfaces: Vec::new() }
    }

    /// The ground of `m` as a reading takes it: [`Ground::of`], and the toposurfaces too (or with `only` a toposurface,
    /// that one alone). Nothing is hosted on a toposurface, so what stands on the ground asks [`Ground::of`].
    pub fn read(m: &Model, only: Option<Id>) -> Ground {
        if let Some((id, t)) = only.and_then(|id| m.toposurfaces().find(|(i, _)| *i == id)) {
            return Ground { tops: Vec::new(), surfaces: vec![(id, m.toposurface_kept(t))] };
        }
        let mut ground = Ground::of(m, only);
        if only.is_none() {
            ground.surfaces = m.toposurfaces().map(|(id, t)| (id, m.toposurface_kept(t))).collect();
        }
        ground
    }

    /// Whether there is no ground at all.
    pub fn is_empty(&self) -> bool {
        self.tops.is_empty() && self.surfaces.is_empty()
    }

    /// The ground at `q`: the toposolid (or sub-division) whose top is highest there, how high, mm in the project's z,
    /// and that top's plane. None where no toposolid lies under `q`.
    pub fn at(&self, q: P2) -> Option<(Id, f64, Plane)> {
        let mut best: Option<(Id, f64, Plane)> = None;
        for (id, [lo, hi], pieces) in &self.tops {
            if q.0 < lo.0 - TOL || q.1 < lo.1 - TOL || q.0 > hi.0 + TOL || q.1 > hi.1 + TOL {
                continue;
            }
            for (_, (ring, plane)) in pieces.near(&[q.0 - NEAR, q.1 - NEAR, q.0 + NEAR, q.1 + NEAR]) {
                if in_convex(ring, q) {
                    let z = plane.at(q);
                    if z.is_finite() && best.is_none_or(|(_, top, _)| z > top) {
                        best = Some((*id, z, *plane));
                    }
                }
            }
        }
        for (id, kept) in &self.surfaces {
            if let Some((_, plane)) = kept.index.piece(&kept.pieces, q) {
                let z = plane.at(q);
                if z.is_finite() && best.is_none_or(|(_, top, _)| z > top) {
                    best = Some((*id, z, *plane));
                }
            }
        }
        best
    }

    /// How high the ground stands at `q`, mm in the project's z.
    pub fn height(&self, q: P2) -> Option<f64> {
        self.at(q).map(|(_, z, _)| z)
    }

    /// Where the ground breaks along the line from `a` to `b`: how far along it, mm, the line crosses an edge of a piece
    /// of a top, in order, with both its ends. Between two of them the ground under the line is one plane.
    pub fn breaks(&self, a: P2, b: P2) -> Vec<f64> {
        let len = (b.0 - a.0).hypot(b.1 - a.1);
        let mut out = vec![0.0, len];
        if !(len.is_finite() && len > 1e-6) {
            return vec![0.0];
        }
        let u = P2((b.0 - a.0) / len, (b.1 - a.1) / len);
        let (lo, hi) = (P2(a.0.min(b.0), a.1.min(b.1)), P2(a.0.max(b.0), a.1.max(b.1)));
        for (_, [tl, th], pieces) in &self.tops {
            if hi.0 < tl.0 - TOL || hi.1 < tl.1 - TOL || lo.0 > th.0 + TOL || lo.1 > th.1 + TOL {
                continue;
            }
            for (_, (ring, _)) in pieces.near(&[lo.0 - NEAR, lo.1 - NEAR, hi.0 + NEAR, hi.1 + NEAR]) {
                let n = ring.len();
                for i in 0..n {
                    let (Some(c), Some(d)) = (ring.get(i), ring.get((i + 1) % n)) else { continue };
                    let e = P2(d.0 - c.0, d.1 - c.1);
                    // Where the line through a and b meets the edge's: none when they run alike.
                    let cross = u.0 * e.1 - u.1 * e.0;
                    if cross.abs() < 1e-12 {
                        continue;
                    }
                    let w = P2(c.0 - a.0, c.1 - a.1);
                    let along = (w.0 * e.1 - w.1 * e.0) / cross;
                    let on_edge = (w.0 * u.1 - w.1 * u.0) / cross;
                    if along > 1e-3 && along < len - 1e-3 && (-1e-9..=1.0 + 1e-9).contains(&on_edge) {
                        out.push(along);
                    }
                }
            }
        }
        out.sort_by(f64::total_cmp);
        out.dedup_by(|x, y| (*x - *y).abs() < 1e-3);
        out
    }
}

/// The toposolid `key` of command `c` names, if it names one.
pub(crate) fn toposolid_opt(c: &str, m: &Model, p: &Value, key: &str) -> Result<Option<Id>, String> {
    let Some(g) = id_opt(c, p, key)? else { return Ok(None) };
    let id = m.elements.id(g).ok_or_else(|| bad(c, format!("no element {g}")))?;
    match m.elements.get(id) {
        Some(Element::Toposolid(_)) => Ok(Some(id)),
        _ => Err(bad(c, format!("`{key}`: {id} is not a toposolid"))),
    }
}

/// A compass bearing, degrees clockwise from north (+y), of the direction `d` in plan: 0 north, 90 east.
fn bearing(d: P2) -> f64 {
    let b = d.0.atan2(d.1).to_degrees();
    hundredth(if b < 0.0 { b + 360.0 } else { b }) % 360.0
}

/// The `ground_at` command.
pub fn ground_at(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "ground_at";
    only(c, p, &["at", "points", "id"])?;
    let m = &s.model;
    let asked: Vec<P2> = match (point_opt(c, p, "at")?, absent(p.get("points"))) {
        (Some(q), true) => vec![q],
        (None, false) => points(c, p, "points")?,
        _ => return Err(bad(c, "give `at` [x, y], one point, or `points` [[x, y], …], several")),
    };
    if asked.len() > MAX_POINTS {
        return Err(bad(c, format!("`points` has more than {MAX_POINTS} points")));
    }
    // `id` may be a toposurface: read alone, as a toposolid is with its sub-divisions.
    let only = match id_opt(c, p, "id")?.and_then(|g| m.elements.id(g)) {
        Some(id) if matches!(m.elements.get(id), Some(Element::Toposurface(_))) => Some(id),
        _ => toposolid_opt(c, m, p, "id")?,
    };
    let ground = Ground::read(m, only);
    // True north from project north: a direction in plan as the active site's map turns it.
    let site = m.site();
    let origin = site.to_shared([0.0; 3]);
    let on_map = |d: P2| {
        let q = site.to_shared([d.0, d.1, 0.0]);
        P2(q[0] - origin[0], q[1] - origin[1])
    };
    let read: Vec<Value> = asked
        .iter()
        .map(|q| match ground.at(*q) {
            Some((id, z, plane)) => {
                let slope = plane.g.0.hypot(plane.g.1);
                // The way down: against the gradient; none on the level.
                let down = (slope > 1e-9).then_some(P2(-plane.g.0 / slope, -plane.g.1 / slope));
                json!({
                    "at": q,
                    "id": id,
                    "z": hundredth(z),
                    "slope": hundredth(slope * 100.0),
                    "slope_degrees": hundredth(slope.atan().to_degrees()),
                    "aspect": down.map(bearing),
                    "aspect_true": down.map(|d| bearing(on_map(d))),
                })
            }
            None => json!({"at": q, "id": null, "z": null, "slope": null, "slope_degrees": null, "aspect": null, "aspect_true": null}),
        })
        .collect();
    Ok(json!({"points": read}))
}
