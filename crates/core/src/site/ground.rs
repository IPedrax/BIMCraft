//! The ground under a point: the tops of the project's toposolids and their sub-divisions held once, and asked how high
//! they stand at a point in plan and which way they fall there ([the site](../../../../docs/areas/site.md#ground-height)).
//! What stands on the ground reads it here: scattered components, a stepped wall, and `ground_height` for agents.

use serde_json::{Value, json};

use crate::commands::{absent, bad, hundredth, id_opt, only, point_opt, points};
use crate::engine::Session;
use crate::geom::P2;
use crate::model::{Element, Id, MAX_POINTS, Model, TOL};
use crate::site::topo::{self, Piece};
use crate::walls::Plane;

/// The tops of some toposolids, each with its box in plan, ready to be asked about many points.
pub struct Ground {
    tops: Vec<(Id, [P2; 2], Vec<Piece>)>,
}

/// Whether `q` is in convex `ring`, on its edge too: on the same side of every edge, whichever way round it runs.
fn in_convex(ring: &[P2], q: P2) -> bool {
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
        Ground { tops }
    }

    /// Whether there is no ground at all.
    pub fn is_empty(&self) -> bool {
        self.tops.is_empty()
    }

    /// The ground at `q`: the toposolid (or sub-division) whose top is highest there, how high, mm in the project's z,
    /// and that top's plane. None where no toposolid lies under `q`.
    pub fn at(&self, q: P2) -> Option<(Id, f64, Plane)> {
        let mut best: Option<(Id, f64, Plane)> = None;
        for (id, [lo, hi], pieces) in &self.tops {
            if q.0 < lo.0 - TOL || q.1 < lo.1 - TOL || q.0 > hi.0 + TOL || q.1 > hi.1 + TOL {
                continue;
            }
            for (ring, plane) in pieces {
                if in_convex(ring, q) {
                    let z = plane.at(q);
                    if z.is_finite() && best.is_none_or(|(_, top, _)| z > top) {
                        best = Some((*id, z, *plane));
                    }
                }
            }
        }
        best
    }

    /// How high the ground stands at `q`, mm in the project's z.
    pub fn height(&self, q: P2) -> Option<f64> {
        self.at(q).map(|(_, z, _)| z)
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

/// The `ground_height` command.
pub fn ground_height(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "ground_height";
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
    let ground = Ground::of(m, toposolid_opt(c, m, p, "id")?);
    let read: Vec<Value> = asked
        .iter()
        .map(|q| match ground.at(*q) {
            Some((id, z, plane)) => {
                let slope = plane.g.0.hypot(plane.g.1);
                // The way down: against the gradient, a unit in plan; none on the level.
                let toward = (slope > 1e-9).then(|| [hundredth(-plane.g.0 / slope), hundredth(-plane.g.1 / slope)]);
                json!({"at": q, "id": id, "z": hundredth(z), "slope": hundredth(slope * 100.0), "toward": toward})
            }
            None => json!({"at": q, "id": null, "z": null, "slope": null, "toward": null}),
        })
        .collect();
    Ok(json!({"points": read}))
}
