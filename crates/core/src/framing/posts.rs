//! A post already in the model can take the place of an ordinary grid stud. This is part of the derived layout: a
//! permanent member edit here would leave a hole behind when the post moves.

use std::collections::BTreeMap;

use super::{EPS, Framing, Role};
use crate::geom;
use crate::model::{Element, Id, Model, heading};
use crate::phasing::{self, CREATED, DEMOLISHED, OPTION};
use crate::walls::{self, Plane, Prism};

/// Clip the post to the stud's four sides and the part where their height intervals overlap. A shared face has no volume.
/// Measure area near the origin so a wall far from the origin gives the same answer.
fn intersects(stud: &Prism, post: &Prism) -> bool {
    let mut ring = post.ring.clone();
    for (a, b) in geom::ring_edges(&stud.ring) {
        ring = geom::clip(&ring, |q| (b - a).cross(q - a));
        if ring.len() < 3 {
            return false;
        }
    }
    ring = geom::clip(&ring, |q| post.top.at(q) - stud.bottom.at(q) - EPS);
    ring = geom::clip(&ring, |q| stud.top.at(q) - post.bottom.at(q) - EPS);
    for q in &mut ring {
        *q = *q - stud.ring[0];
    }
    geom::area(&ring).abs() > EPS
}

/// Only replace an unedited grid stud entirely inside a straight rectangular post that stands whenever the wall stands.
/// Keep end studs, junction backing and partial overlaps for review. The test uses the stud as edited, including slopes.
pub(super) fn check(m: &Model, id: Id, f: &mut Framing, omitted: &dyn Fn(Id) -> bool) {
    let Some(host @ Element::Wall(w)) = m.elements.get(id) else { return };
    let studs = f.members.iter().filter(|member| member.role == Role::Stud);
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for stud in studs.clone() {
        lo[0] = lo[0].min(stud.s[0]);
        hi[0] = hi[0].max(stud.s[1]);
        lo[1] = lo[1].min(stud.across[0]);
        hi[1] = hi[1].max(stud.across[1]);
        lo[2] = lo[2].min(stud.bottom[0]).min(stud.bottom[1]);
        hi[2] = hi[2].max(stud.top[0]).max(stud.top[1]);
    }
    if lo[2] >= hi[2] {
        return;
    }
    let mut hits = BTreeMap::new();
    for post in m.lookup().columns_between(lo[2], hi[2]) {
        let Some(e @ Element::StructuralColumn(col)) = m.elements.get(post) else { continue };
        let Some(t) = m.column_type(e) else { continue };
        if col.imported.is_some() || omitted(post) {
            continue;
        }
        let d = col.at - f.origin;
        let (s, a, r) = (d.dot(f.x_axis), d.dot(f.depth_axis()), t.width.hypot(t.depth) * 0.5);
        if s + r <= lo[0] || s - r >= hi[0] || a + r <= lo[1] || a - r >= hi[1] || !phasing::stand_together(m, host, e) {
            continue;
        }
        let mut near = studs
            .clone()
            .filter(|stud| s + r > stud.s[0] && s - r < stud.s[1] && a + r > stud.across[0] && a - r < stud.across[1])
            .peekable();
        if near.peek().is_none() {
            continue;
        }
        let attached = col.attach_top.is_some() || col.attach_base.is_some();
        let (base, top) = m.column_span(e);
        let pieces = if attached {
            walls::column_prisms(m, e)
        } else {
            m.column_pieces(e)
                .into_iter()
                .map(|ring| Prism { ring, bottom: Plane::flat(base), top: Plane::flat(top), curve: None })
                .collect()
        };
        let plain = !attached
            && !t.round
            && t.profile.is_none()
            && [CREATED, DEMOLISHED, OPTION].iter().all(|k| phasing::value(m, host, k) == phasing::value(m, e, k));
        let u = heading(col.angle);
        for member in near {
            let stud = f.prism(member);
            if !pieces.iter().any(|p| intersects(&stud, p)) {
                continue;
            }
            let covers = plain
                && member.key.strip_prefix("stud/").is_some_and(|k| k.parse::<i64>().is_ok())
                && !w.framing_edits.iter().any(|edit| edit.key == member.key)
                && stud.ring.iter().all(|q| {
                    let v = *q - col.at;
                    v.dot(u).abs() <= t.width * 0.5 + EPS
                        && v.dot(u.perp()).abs() <= t.depth * 0.5 + EPS
                        && stud.bottom.at(*q) >= base - EPS
                        && stud.top.at(*q) <= top + EPS
                });
            hits.entry(member.key.clone()).or_insert_with(Vec::new).push((post, covers));
        }
    }
    if hits.is_empty() {
        return;
    }
    f.members.retain(|member| {
        let Some(posts) = hits.get(&member.key) else { return true };
        let remove = posts.iter().any(|(_, covers)| *covers);
        for (post, covers) in posts {
            let action = if *covers {
                "omitted inside"
            } else if remove {
                "also intersects"
            } else {
                "kept for review, intersects"
            };
            f.warnings.push(format!("wall {id}: stud `{}` {action} structural column {post}", member.key));
        }
        !remove
    });
}
