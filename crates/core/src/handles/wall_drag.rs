//! Landing points for the horizontal grips of straight walls in 3D.

use std::collections::BTreeSet;

use super::Handle;
use crate::geom::P2;
use crate::ids::Changed;
use crate::model::{Id, Model, TOL, Wall};
use crate::walls;

const REFERENCE_REACH: f64 = 3000.0;

/// The free-drag length increment and the optional wall-to-wall clearance, in mm.
#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub step: f64,
    pub clearance: f64,
}

impl Default for Options {
    fn default() -> Self {
        Self { step: 10.0, clearance: 0.0 }
    }
}

/// The wall's location line, pointing from the fixed end to the dragged grip.
pub struct Stretch<'a> {
    model: &'a Model,
    id: Id,
    wall: &'a Wall,
    fixed: P2,
    axis: P2,
    cap: [P2; 2],
}

/// An exact landing and the guide to draw between the two walls.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reference {
    pub wall: Id,
    pub at: P2,
    pub guide: [P2; 2],
    pub clearance: Option<f64>,
}

impl<'a> Stretch<'a> {
    pub fn of(model: &'a Model, id: Id, handle: Handle) -> Option<Self> {
        let wall = model.wall(id)?;
        let (fixed, grip) = match handle {
            Handle::Start => (wall.end, wall.start),
            Handle::End => (wall.start, wall.end),
            _ => return None,
        };
        if wall.arc != 0.0 || wall.slant != 0.0 || grip.dist(fixed) <= TOL {
            return None;
        }
        let axis = (grip - fixed).unit();
        let left = (wall.end - wall.start).unit().perp();
        let (ext, int) = walls::faces(model, wall);
        Some(Self { model, id, wall, fixed, axis, cap: [left * ext, left * int] })
    }

    pub fn length(&self, at: P2) -> f64 {
        self.fixed.dist(at)
    }

    pub fn at_length(&self, raw: P2, length: f64) -> Option<P2> {
        (length > TOL && self.length(raw) > TOL).then(|| self.fixed + (raw - self.fixed).unit() * length)
    }

    pub fn free(&self, raw: P2, step: f64) -> Option<P2> {
        let length = self.length(raw);
        if length <= TOL {
            return None;
        }
        if step <= 0.0 {
            return Some(raw);
        }
        self.at_length(raw, (length / step).round() * step)
    }

    /// Exact alignments along the original stretch axis, and clearances measured from the new end cap to a nearby wall.
    pub fn references(&self, raw: P2, clearance: f64, visible: impl Fn(Id) -> bool) -> Vec<Reference> {
        let m = self.model;
        let at = ([raw.0, raw.1, raw.0, raw.1], m.base_z(self.wall), m.top_z(self.wall));
        let mut found = Vec::new();
        for id in m.lookup().walls_near_at(&[at], REFERENCE_REACH + clearance.max(0.0)) {
            let Some(w) = m.wall(id).filter(|w| id != self.id && w.arc == 0.0 && w.slant == 0.0 && walls::stacked(m, self.wall, w)) else {
                continue;
            };
            if !visible(id) {
                continue;
            }
            let span = w.end - w.start;
            let length = span.length();
            if length <= TOL {
                continue;
            }
            let along = span.unit();
            let left = along.perp();
            let (ext, int) = walls::faces(m, w);
            for corner in [w.start, w.end] {
                let distance = (corner - self.fixed).dot(self.axis);
                let at = self.fixed + self.axis * distance;
                if distance > TOL && (TOL..=REFERENCE_REACH).contains(&at.dist(corner)) {
                    // A guide crossing open space is an alignment. An end landing against the body is a potential join.
                    let away = (at - corner).dot(left);
                    let side = (at - w.start).dot(along);
                    if side < -TOL || side > length + TOL || away < int - TOL || away > ext + TOL {
                        found.push(Reference { wall: id, at, guide: [at, corner], clearance: None });
                    }
                }
            }
            let cross = self.axis.cross(along);
            if cross.abs() > 1e-6 {
                let distance = (w.start - self.fixed).cross(along) / cross;
                let at = self.fixed + self.axis * distance;
                let along_at = (at - w.start).dot(along);
                if distance > TOL && (along_at < -TOL || along_at > length + TOL) {
                    let end = if along_at < 0.0 { w.start } else { w.end };
                    if at.dist(end) <= REFERENCE_REACH {
                        found.push(Reference { wall: id, at, guide: [at, end], clearance: None });
                    }
                }
            }
            if clearance > 0.0 {
                let outer = [w.start + left * ext, w.end + left * ext];
                let inner = [w.start + left * int, w.end + left * int];
                let faces = [
                    (outer, left, None),
                    (inner, left * -1.0, None),
                    ([outer[0], inner[0]], along * -1.0, Some(false)),
                    ([outer[1], inner[1]], along, Some(true)),
                ];
                for (face, normal, cap) in faces {
                    if let Some(target) = self.clearance(id, face, normal, clearance)
                        && cap.is_none_or(|at_end| !walls::joined_at(m, id, at_end, None))
                    {
                        found.push(target);
                    }
                }
            }
        }
        found
    }

    fn clearance(&self, wall: Id, [a, b]: [P2; 2], normal: P2, gap: f64) -> Option<Reference> {
        let approach = self.axis.dot(normal);
        if approach >= -1e-6 {
            return None;
        }
        let [l, r] = self.cap;
        let (left, right) = (l.dot(normal), r.dot(normal));
        let distance = (gap - (self.fixed - a).dot(normal) - left.min(right)) / approach;
        if distance <= TOL {
            return None;
        }
        let at = self.fixed + self.axis * distance;
        let face = b - a;
        let along = face.unit();
        let foot = |q: P2| (q - a).dot(along);
        let len = face.length();
        let nearest = if (left - right).abs() < 1e-6 {
            // For parallel faces, choose the middle of their common projected span.
            let (l, r) = (foot(at + l), foot(at + r));
            let (lo, hi) = (l.min(r).max(0.0), l.max(r).min(len));
            if lo > hi {
                return None;
            }
            (lo + hi) * 0.5
        } else {
            foot(at + if left < right { l } else { r })
        };
        if !(0.0..=len).contains(&nearest) {
            return None;
        }
        let on_face = a + along * nearest;
        Some(Reference { wall, at, guide: [on_face + normal * gap, on_face], clearance: Some(gap) })
    }
}

/// Check both outgoing joins and incoming tees around the walls moved by a grip.
pub(crate) fn connections_preserved(before: &Model, after: &Model) -> bool {
    let changed = match after.elements.changed_since(&before.elements) {
        Changed::Ids(ids) => ids.into_iter().filter(|id| after.wall(*id).is_some() || before.wall(*id).is_some()).collect(),
        Changed::All => before.lookup().walls().chain(after.lookup().walls()).collect(),
    };
    fn connections(m: &Model, changed: &BTreeSet<Id>) -> BTreeSet<(Id, bool, Id)> {
        let bounds: Vec<_> =
            changed.iter().filter_map(|id| m.wall(*id)).map(|w| (crate::derived::axis_box(w), m.base_z(w), m.top_z(w))).collect();
        let thickest = m.types.wall.values().map(|t| t.thickness).filter(|t| t.is_finite()).fold(0.0, f64::max);
        let near = m.lookup().walls_near_at(&bounds, thickest + TOL);
        let mut pairs = BTreeSet::new();
        for id in near {
            for end in [false, true] {
                for other in walls::joined(m, id, end).0 {
                    if changed.contains(&id) || changed.contains(&other) {
                        pairs.insert((id, end, other));
                    }
                }
            }
        }
        pairs
    }
    connections(before, &changed) == connections(after, &changed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Session;
    use serde_json::json;

    const TWO_WALLS: &str = r#"wall {"points": [[0, 0], [2200, 0]]}
wall {"points": [[4000, -1500], [4000, 1500]]}"#;

    fn fixture() -> (Session, Id, Id) {
        let mut session = Session::new();
        session.script(TWO_WALLS).unwrap();
        let ids: Vec<_> = session.model.lookup().walls().collect();
        (session, ids[0], ids[1])
    }

    #[test]
    fn wall_end_rounding_keeps_bearing_from_either_fixed_end() {
        let (s, id, _) = fixture();
        let m = &s.model;
        let w = m.wall(id).unwrap();
        for (handle, fixed) in [(Handle::Start, w.end), (Handle::End, w.start)] {
            let stretch = Stretch::of(m, id, handle).unwrap();
            let raw = fixed + P2(1000.0, 628.0);
            let to = stretch.free(raw, 10.0).unwrap();
            assert!((to.dist(fixed) - 1180.0).abs() < 1e-6);
            assert!((to - fixed).cross(raw - fixed).abs() < 1e-6);
            assert_eq!(stretch.free(raw, 0.0), Some(raw));
        }
    }

    #[test]
    fn wall_end_clearance_measures_between_faces_and_respects_visibility() {
        let (s, id, other) = fixture();
        let m = &s.model;
        let stretch = Stretch::of(m, id, Handle::End).unwrap();
        let wall = m.wall(other).unwrap();
        let (exterior, _) = walls::faces(m, wall);
        let gap = 603.0;
        let raw = P2(4000.0 - exterior - gap, 0.0);
        let targets = stretch.references(raw, gap, |_| true);
        let found = targets.into_iter().find(|r| r.wall == other && r.clearance.is_some()).unwrap();
        assert!(found.at.dist(raw) < 1e-6);
        assert!((found.guide[0].dist(found.guide[1]) - gap).abs() < 1e-6);
        assert!(stretch.references(raw, gap, |_| false).is_empty());
    }

    #[test]
    fn wall_end_move_preserves_existing_joins_and_rolls_back_new_joins_in_both_directions() {
        let (mut s, id, other) = fixture();
        let host = s.model.wall(other).cloned().unwrap();
        let before = s.model.wall(id).cloned().unwrap();
        let move_end = |s: &mut Session, id: Id, by: [f64; 2]| {
            s.execute("move", &json!({"ids": [id], "by": by, "end": "end", "keep_wall_connections": true}))
        };
        assert!(move_end(&mut s, id, [1800.0, 0.0]).unwrap_err().contains("would change a wall connection"));
        assert_eq!(s.model.wall(id), Some(&before));
        assert_eq!(s.model.wall(other), Some(&host));
        move_end(&mut s, id, [1000.0, 0.0]).unwrap();
        assert_eq!(s.model.wall(id).unwrap().end, P2(3200.0, 0.0));

        // The moving wall is the tee's host. Extending it to the other wall's start makes an incoming connection.
        let mut s = Session::new();
        s.script(
            r#"wall {"points": [[0, 0], [2200, 0]]}
wall {"points": [[3100, 0], [3100, 1500]]}
wall {"points": [[0, 0], [0, -1500]]}"#,
        )
        .unwrap();
        let ids: Vec<_> = s.model.lookup().walls().collect();
        assert_eq!(walls::joined(&s.model, ids[0], false).0, [ids[2]]);
        assert!(move_end(&mut s, ids[0], [1500.0, 0.0]).unwrap_err().contains("would change a wall connection"));
        assert_eq!(s.model.wall(ids[0]).unwrap().end, P2(2200.0, 0.0));
        move_end(&mut s, ids[0], [403.0, 0.0]).unwrap();
        assert_eq!(s.model.wall(ids[0]).unwrap().end, P2(2603.0, 0.0));
        assert_eq!(walls::joined(&s.model, ids[0], false).0, [ids[2]]);
    }
}
