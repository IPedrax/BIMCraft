//! The project's rest marks in a family's plan (`guide_refs.rs`, the project's): the pointer resting on a point a tool
//! snaps to (an end, a middle, a centre, a crossing, a text's point) fills a ring there, and once it closes the point is
//! marked, as the project marks it (a rest on it again takes the mark off; three at most, the oldest going first). A marked
//! point, and the points a tool has picked so far, lend guides that run level and upright through them, which a free point
//! snaps along and two of which cross, as the project's alignment guides do (`AlignmentGuideService`).
use bimcraft_core::alignment::{AlignmentConfig, AlignmentGuideService, AlignmentResult, GuideContext, ReferencePoint, ReferenceType};
use bimcraft_core::geom::P2;
use bimcraft_core::snap::{Found, Kind, Snaps};
use egui::{Painter, Pos2, Stroke, vec2};

/// What a family's plan has marked by a rest, and the rest under way.
#[derive(Clone, Debug, Default)]
pub(crate) struct RestMarks {
    /// The points marked, oldest first.
    pub(crate) points: Vec<P2>,
    /// The rest under way: the point it is on, where the pointer was on screen when it began, and when (seconds).
    dwell: Option<(P2, Pos2, f64)>,
    /// A point marked or unmarked a moment ago, left alone while the pointer stays on it: no taking back what was just done.
    quiet: Option<P2>,
}

/// Whether a snap is to a point a rest can mark: what a line or an edge would be (Nearest) is not one.
fn point_kind(k: Kind) -> bool {
    matches!(
        k,
        Kind::Endpoint
            | Kind::Midpoint
            | Kind::Intersection
            | Kind::Centre
            | Kind::Quadrant
            | Kind::Anchor
            | Kind::Perpendicular
            | Kind::Tangent
    )
}

impl RestMarks {
    /// A frame of the rest at pointer `here` (on screen) over `found`, at time `now` (seconds), with the Snaps dialog's Mark
    /// on Hover `on`: the ring's point and how far round it is while it fills; once full, the point marked (or its mark
    /// taken off) and no ring.
    pub(crate) fn tick(&mut self, found: Option<&Found>, here: Pos2, now: f64, on: bool) -> Option<(P2, f32)> {
        let Some(f) = found.filter(|f| on && point_kind(f.kind)) else {
            self.dwell = None;
            self.quiet = None;
            return None;
        };
        if self.quiet.is_some_and(|q| q.dist(f.at) < 1e-6) {
            self.dwell = None;
            return None;
        }
        self.quiet = None;
        let held = self.dwell.filter(|(p, from, _)| p.dist(f.at) < 1e-6 && from.distance(here) <= crate::guide_refs::STILL);
        let Some((_, _, start)) = held else {
            self.dwell = Some((f.at, here, now));
            return None;
        };
        let t = now - start;
        if t < crate::guide_refs::DEAD {
            return None;
        }
        let progress = ((t - crate::guide_refs::DEAD) / crate::guide_refs::FILL).min(1.0);
        if progress < 1.0 {
            return Some((f.at, progress as f32));
        }
        match self.points.iter().position(|p| p.dist(f.at) < 1e-6) {
            Some(k) => {
                self.points.remove(k);
            }
            None => {
                self.points.push(f.at);
                if self.points.len() > crate::guide_refs::CAP {
                    self.points.remove(0);
                }
            }
        }
        (self.dwell, self.quiet) = (None, Some(f.at));
        None
    }

    /// The guides through the marked points and `from` (the points a tool has picked) that a point at `at` is within
    /// `tolerance` (mm) of: the nearest first, two that cross where they cross.
    pub(crate) fn guides(&self, at: P2, from: &[P2], tolerance: f64) -> Vec<AlignmentResult> {
        if self.points.is_empty() && from.is_empty() {
            return Vec::new();
        }
        let points = self.points.iter().map(|p| ReferencePoint { point: *p, kind: ReferenceType::Endpoint, wall_id: None }).collect();
        let ctx = GuideContext { chain: from.to_vec(), lines: Vec::new(), points };
        AlignmentGuideService::from_context(&ctx, AlignmentConfig::default()).find_alignments(at, from.last().copied(), tolerance)
    }

    /// `found` (a snap at the pointer's `q`) put on the guides the Snaps dialog's Alignment Guides lends it, when it snapped
    /// to nothing else (free, or on an angle guide, along which it stays); and the guides it follows, for drawing.
    pub(crate) fn guided(&self, found: Found, q: P2, from: &[P2], tolerance: f64, snaps: &Snaps) -> (Found, Vec<AlignmentResult>) {
        if !snaps.alignment_guides || !matches!(found.kind, Kind::Free | Kind::Angle) {
            return (found, Vec::new());
        }
        let at = if found.kind == Kind::Angle { found.at } else { q };
        // On an angle guide, only the guides that cross it where it runs.
        let on_guide = |p: P2| {
            found.guide.is_none_or(|g| {
                let (u, d) = (P2(g.angle.to_radians().cos(), g.angle.to_radians().sin()), p - g.from);
                (u.0 * d.1 - u.1 * d.0).abs() <= 0.5
            })
        };
        let guides: Vec<AlignmentResult> = self.guides(at, from, tolerance).into_iter().filter(|a| on_guide(a.snapped_point)).collect();
        match guides.first() {
            Some(a) => (Found { at: bimcraft_core::geom::micron(a.snapped_point), ..found }, guides),
            None => (found, guides),
        }
    }

    /// The marked points (a halo and a dot each, as the project's) and the ring filling, over the plan.
    pub(crate) fn paint(&self, p: &Painter, screen: &dyn Fn(P2) -> Pos2, ring: Option<(P2, f32)>) {
        let ink = crate::style::guide_ink();
        let hair = 1.0 / p.pixels_per_point();
        for q in &self.points {
            let c = screen(*q);
            p.circle_stroke(c, 6.5, Stroke::new(hair, ink.anchor.gamma_multiply(0.5)));
            p.circle_filled(c, 2.5, ink.core);
        }
        if let Some((at, progress)) = ring {
            crate::canvas::dwell_ring(p, screen(at), progress);
        }
    }
}

/// The guides a point follows, drawn as the project draws them (`canvas::alignment_shapes`) in a view `view`, and what
/// holds the point for its marker.
pub(crate) fn paint_guides(
    p: &Painter,
    guides: &[AlignmentResult],
    screen: &dyn Fn(P2) -> Pos2,
    view: &bimcraft_core::render::View,
) -> crate::canvas::Lock {
    let along = |d: P2| {
        let (x, y) = view.along(d);
        vec2(x as f32, y as f32)
    };
    let look = crate::canvas::GuideLook::of(p, false);
    p.extend(crate::canvas::alignment_shapes(guides, screen, along, look));
    match guides {
        [] => crate::canvas::Lock::Free,
        [one] => crate::canvas::Lock::One(along(one.axis.direction()).normalized()),
        _ => crate::canvas::Lock::Cross,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bimcraft_core::snap::Found;

    fn at(p: P2, kind: Kind) -> Found {
        Found { at: p, kind, guide: None, source: None, face: None }
    }

    #[test]
    fn a_rest_marks_the_point_once_the_ring_closes_and_another_takes_it_off() {
        let mut r = RestMarks::default();
        let end = at(P2(30.0, 0.0), Kind::Endpoint);
        let here = Pos2::new(100.0, 100.0);
        assert_eq!(r.tick(Some(&end), here, 0.0, true), None, "begun");
        assert_eq!(r.tick(Some(&end), here, 0.1, true), None, "a moment's grace");
        let (p, k) = r.tick(Some(&end), here, 0.3, true).expect("filling");
        assert_eq!(p, P2(30.0, 0.0));
        assert!(k > 0.0 && k < 1.0);
        assert_eq!(r.tick(Some(&end), here, 0.5, true), None);
        assert_eq!(r.points, [P2(30.0, 0.0)], "marked");
        // Staying there changes nothing; leaving and resting again takes it off.
        assert_eq!(r.tick(Some(&end), here, 0.9, true), None);
        assert_eq!(r.points.len(), 1);
        r.tick(None, here, 1.0, true);
        for t in [1.1, 1.3, 1.6] {
            r.tick(Some(&end), here, t, true);
        }
        assert!(r.points.is_empty());
        // A line's nearest point, or Mark on Hover off, marks nothing.
        for t in [2.0, 2.3, 2.6] {
            r.tick(Some(&at(P2(10.0, 0.0), Kind::Nearest)), here, t, true);
            r.tick(Some(&end), here, t + 5.0, false);
        }
        assert!(r.points.is_empty());
    }

    #[test]
    fn a_marked_point_lends_a_free_point_its_level_and_upright_guides() {
        let r = RestMarks { points: vec![P2(30.0, 0.0)], ..Default::default() };
        let snaps = Snaps::default();
        let (f, guides) = r.guided(at(P2(31.0, 47.0), Kind::Free), P2(30.6, 47.0), &[], 2.0, &snaps);
        assert_eq!(f.at, P2(30.0, 47.0), "upright through the mark");
        assert_eq!(guides.len(), 1);
        // An end snapped to is the end's.
        let (f, _) = r.guided(at(P2(5.0, 5.0), Kind::Endpoint), P2(30.6, 47.0), &[], 2.0, &snaps);
        assert_eq!(f.at, P2(5.0, 5.0));
    }
}
