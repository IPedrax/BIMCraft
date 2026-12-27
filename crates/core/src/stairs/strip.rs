//! The contrast strips along a stair's nosings: one across each step, so its edge is seen going down. A strip lies on the
//! step's finished top, set back from its front edge, between the stringers; its type says how wide, how far back and of what.

use super::treads::{edges, made, sides};
use super::{Layout, PartKind, Role, Shape, Solid, all_nosings, ccw, pan, reach, run_stringers};
use crate::geom::{self, P2};
use crate::model::{Model, Stair, StairType};
use crate::walls::Plane;

/// How far a strip stands over the step, mm: enough to be seen as a face of its own, whether it is laid on or let in flush.
const PROUD: f64 = 1.0;

/// One strip: its outline in plan, the height of the step it lies on and the way the stair goes there.
pub struct Strip {
    pub ring: Vec<P2>,
    pub z: f64,
    way: P2,
}

impl Strip {
    /// Its lines across the step, as a plan draws them: its back one, and its front one where it stands back from the edge
    /// (`apart`), which has a line of its own.
    pub fn lines(&self, apart: bool) -> Vec<(P2, P2)> {
        let far = |(a, b): &(P2, P2)| (*a + *b).dot(self.way) / 2.0;
        let mut across: Vec<(P2, P2)> = geom::ring_edges(&self.ring).filter(|(a, b)| (*b - *a).unit().dot(self.way).abs() < 0.02).collect();
        across.retain(|(a, b)| a.dist(*b) > 1.0);
        across.sort_by(|a, b| far(b).total_cmp(&far(a)));
        across.truncate(if apart { 2 } else { 1 });
        across
    }
}

/// The strips of stair `st`, laid out as `l`; none where its type has none.
pub fn strips(m: &Model, st: &Stair, t: &StairType, l: &Layout) -> Vec<Strip> {
    if t.strip_width <= 0.0 {
        return Vec::new();
    }
    let (near, far) = (t.strip_setback.max(0.0), t.strip_setback.max(0.0) + t.strip_width);
    let out = reach(t);
    let mut made_of = Vec::new();
    for run in l.runs.iter().filter(|r| r.risers > 0) {
        let (right, left) = if made(t, st) {
            let [left, right] = edges(t, sides(t, st), run.width);
            (-right.to, left.to)
        } else {
            let half = run.width / 2.0 - run_stringers(run, t).map_or(0.0, |(w, _)| w);
            (-half, half)
        };
        if left - right <= 1.0 {
            continue;
        }
        let each = (run.z.1 - run.z.0) / f64::from(run.risers);
        let going = if run.risers > 1 { run.going() } else { st.tread };
        for k in 1..=run.risers {
            let line = if k == run.risers { run.length } else { f64::from(k - 1) * going };
            // No farther back than the next riser.
            let (a, b) = (line - out + near, (line - out + far).min(line + going));
            if b - a <= 1.0 {
                continue;
            }
            let at = |along: f64, across: f64| run.start + run.u * along + run.u.perp() * across;
            let ring = vec![at(a, right), at(b, right), at(b, left), at(a, left)];
            made_of.push(Strip { ring, z: run.z.0 + f64::from(k) * each, way: run.u });
        }
    }
    // The steps no run has: winders, round an arc, a spiral's.
    let nosings = all_nosings(m, st, l);
    for s in &nosings {
        let back = s.out * -1.0;
        let mid = (s.a + s.b) * 0.5;
        // Cut to the step it is on, which narrows toward the inside of a turn.
        let on = |ring: &[P2]| geom::contains(ring, mid + back * ((near + far) / 2.0));
        let ring = match l.pads.iter().find(|p| (p.z - s.z).abs() < 1.0 && on(&p.ring)) {
            Some(p) => {
                let behind = geom::clip(&p.ring, |q| (q - s.a).dot(back) - near);
                let band = geom::clip(&behind, |q| far - (q - s.a).dot(back));
                // Between the stringers, as the tread's pan is.
                pan::held(l, &nosings, p, t).iter().fold(band, |ring, (q0, n)| geom::clip(&ring, |q| (q - *q0).dot(*n)))
            }
            None => vec![s.a + back * near, s.a + back * far, s.b + back * far, s.b + back * near],
        };
        if ring.len() >= 3 && geom::area(&ring).abs() > 1.0 {
            made_of.push(Strip { ring, z: s.z, way: back });
        }
    }
    if t.strip_ends {
        ends(m, st, l, &mut made_of);
    }
    made_of
}

/// `strips` with only each flight's first and last kept: a flight goes from a floor or a landing up to the next, round the
/// winders on its way.
fn ends(m: &Model, st: &Stair, l: &Layout, strips: &mut Vec<Strip>) {
    // The heights a flight ends at, and with them the flight a step is of: the one that climbs to the first of them it is not over.
    let mut stops: Vec<f64> = l.pads.iter().filter(|p| !p.tread).map(|p| p.z).collect();
    stops.extend(m.storeys(st).iter().map(|(_, base, rise)| base + rise));
    stops.sort_by(f64::total_cmp);
    let flight = |z: f64| stops.partition_point(|s| *s < z - 1.0);
    let mut reach: Vec<(f64, f64)> = vec![(f64::INFINITY, f64::NEG_INFINITY); stops.len() + 1];
    for s in strips.iter() {
        if let Some((low, high)) = reach.get_mut(flight(s.z)) {
            (*low, *high) = (low.min(s.z), high.max(s.z));
        }
    }
    strips.retain(|s| reach.get(flight(s.z)).is_some_and(|(low, high)| s.z < low + 1.0 || s.z > high - 1.0));
}

/// The strips as solids, each with a material of its own.
pub(super) fn solids(m: &Model, st: &Stair) -> Vec<Solid> {
    let Some(t) = m.types.stair.get(&st.type_name).filter(|t| t.strip_width > 0.0) else { return Vec::new() };
    let l = super::stair(m, st);
    let solid = |Strip { ring, z, .. }: Strip| {
        let plain = (ccw(ring), Plane::flat(z), Plane::flat(z + PROUD));
        let tris = crate::railings::prism_tris(&plain.0, &plain.1, &plain.2);
        Solid { kind: PartKind::Finishes, role: Role::Strip, shape: Shape::Mesh { tris, plain } }
    };
    strips(m, st, t, &l).into_iter().map(solid).collect()
}
