//! Drawing a pipe, a duct, a cable tray or a conduit in any view: what a click lands on (only a run's centre line and its
//! ends, a fitting's connectors: never the sides, so the drawing goes on along the middle), the height it starts at, and the
//! points of the runs a second click makes, a riser first where the offset has changed since the start. A front end asks
//! these for its plan, its sections and its 3D view alike and runs `pipe` (`duct`, …) with the points.
//!
//! The area: `docs/areas/routing.md` ("Drawing in every view").

use super::Carrier;
use crate::geom::P2;
use crate::irrigation::follow;
use crate::model::{Id, Justify, Model, TOL};
use crate::runs::Geom;
use crate::snap::Kind;
use crate::view3d::{P3, add, dot, mul, sub, unit};

/// What a click lands on: the place on a run's centre line or a connector, of which element, and how.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Caught {
    pub at: P3,
    pub id: Id,
    pub kind: Kind,
}

/// How far, pixels, a pointer reaches: to a point (an end, a middle, a connector) and to a line.
#[derive(Clone, Copy, Debug)]
pub struct Near {
    pub point: f64,
    pub line: f64,
}

fn between(a: P3, b: P3, t: f64) -> P3 {
    add(a, mul(sub(b, a), t))
}

/// What of the routed runs and the fittings `shown` says the view shows lies under pixel `at`, `project` giving the pixel a
/// point of the model is seen at (none, behind the eye): an end, a connector or a middle within reach, the nearest of them;
/// else the nearest point of a centre line. In every view that has a `project`: a section, an elevation, the 3D view.
pub fn centre_near(
    m: &Model,
    shown: &dyn Fn(Id) -> bool,
    project: &dyn Fn(P3) -> Option<(f64, f64)>,
    at: (f64, f64),
    reach: Near,
) -> Option<Caught> {
    let far = |p: P3| project(p).map(|(x, y)| (x - at.0).hypot(y - at.1)).filter(|d| d.is_finite());
    let mut point: Option<(f64, Caught)> = None;
    let mut line: Option<(f64, Caught)> = None;
    let keep = |best: &mut Option<(f64, Caught)>, d: f64, most: f64, c: Caught| {
        if d <= most && best.as_ref().is_none_or(|(b, _)| d < *b) {
            *best = Some((d, c));
        }
    };
    let ports = m.ports();
    for p in ports.iter() {
        if let Some(d) = far(p.at).filter(|d| *d <= reach.point)
            && shown(p.id)
        {
            let kind = if matches!(p.end, super::ports::End::Connector(_)) { Kind::Connector } else { Kind::Endpoint };
            keep(&mut point, d, reach.point, Caught { at: p.at, id: p.id, kind });
        }
    }
    for (&id, e) in m.elements.iter() {
        if super::preference::routed(e).is_none() {
            continue;
        }
        // Straight, or stretch by stretch along the ground where it follows it.
        let Some(course) = follow::course(m, e) else { continue };
        let seen = P2(at.0, at.1);
        let near = |w: &[P3]| {
            let (Some(a), Some(b)) = (w.first().and_then(|p| project(*p)), w.get(1).and_then(|p| project(*p))) else { return false };
            crate::geom::dist_to_segment(seen, P2(a.0, a.1), P2(b.0, b.1)) <= reach.line.max(reach.point)
        };
        if !course.windows(2).any(near) || !shown(id) {
            continue;
        }
        let middle = follow::at(&course, follow::length(&course) / 2.0);
        if let Some((middle, d)) = middle.and_then(|p| Some((p, far(p)?))) {
            keep(&mut point, d, reach.point, Caught { at: middle, id, kind: Kind::Midpoint });
        }
        for w in course.windows(2).filter(|w| near(w)) {
            let (Some(&from), Some(&to)) = (w.first(), w.get(1)) else { continue };
            // The place along it seen nearest: its distance on screen falls and rises once, in perspective too.
            let (mut lo, mut hi) = (0.0_f64, 1.0_f64);
            for _ in 0..60 {
                let (s, t) = (lo + (hi - lo) / 3.0, hi - (hi - lo) / 3.0);
                match (far(between(from, to, s)), far(between(from, to, t))) {
                    (Some(x), Some(y)) if x <= y => hi = t,
                    (Some(_), Some(_)) => lo = s,
                    _ => break,
                }
            }
            let on = between(from, to, f64::midpoint(lo, hi));
            if let Some(d) = far(on) {
                keep(&mut line, d, reach.line, Caught { at: on, id, kind: Kind::Nearest });
            }
        }
    }
    point.or(line).map(|(_, c)| c)
}

/// The height of what of `carrier` a run started at plan point `p` on `level` starts from: an end's or a connector's standing
/// there, else the centre line's of a run passing there. Of several one over another (a riser's two ends), the nearest `z`.
pub fn height_at(m: &Model, level: Id, p: P2, carrier: Carrier, z: f64) -> Option<f64> {
    let nearer = |a: &f64, b: &f64| (a - z).abs().total_cmp(&(b - z).abs());
    let ports = m.ports();
    let end = ports.iter().filter(|q| q.carrier == carrier && P2(q.at[0], q.at[1]).dist(p) <= 1.0).map(|q| q.at[2]).min_by(nearer);
    end.or_else(|| {
        let level = m.guid(level);
        m.elements
            .values()
            .filter(|e| super::preference::routed(e).is_some_and(|(c, r)| c == carrier && r.level == level))
            .filter_map(|e| {
                let g = m.run_geom(e)?;
                let (a, b) = (P2(g.a[0], g.a[1]), P2(g.b[0], g.b[1]));
                if g.vertical() {
                    return (a.dist(p) <= 1.0).then(|| z.clamp(g.a[2].min(g.b[2]), g.a[2].max(g.b[2])));
                }
                let t = (p - a).dot(b - a) / (b - a).dot(b - a);
                if !(0.0..=1.0).contains(&t) || crate::geom::dist_to_segment(p, a, b) > 1.0 {
                    return None;
                }
                // Along the ground, as high as it is there.
                follow::height(&follow::course(m, e)?, p)
            })
            .min_by(nearer)
    })
}

/// The points of the runs a click at `to` makes from `from`, `up` the way the offset is measured (the vertical in plan, the
/// work plane's normal in the 3D view): straight there where both are at one offset; where the offset has changed, first a
/// run square to the plane up (or down) to it, then along; over one point, that alone. Falling `slope` per cent along the
/// way. None where they come to nothing.
pub fn path(from: P3, to: P3, up: P3, slope: f64) -> Option<Vec<P3>> {
    let whole = |p: P3| p.map(|x| (x * 1e3).round() / 1e3 + 0.0);
    let rise = dot(sub(to, from), up);
    let foot = add(from, mul(up, rise));
    let along = sub(to, foot);
    let far = dot(along, along).sqrt();
    let climbs = rise.abs() > TOL;
    let to = add(to, mul(up, -slope / 100.0 * far));
    let points = match (climbs, far > TOL) {
        (false, false) => return None,
        (false, true) => vec![from, to],
        (true, false) => vec![from, foot],
        (true, true) => vec![from, foot, to],
    };
    let points: Vec<P3> = points.into_iter().map(whole).collect();
    points.iter().flatten().all(|x| x.is_finite() && x.abs() <= crate::model::MAX_COORD).then_some(points)
}

/// The height of the centre line of a run of `category`, type `name` and `size`, whose `justify` line is at `z`: what
/// [`path`] works in, so a riser meets the run it turns into.
pub fn centre(m: &Model, category: &str, name: &str, size: Option<super::Size>, justify: Justify, z: f64) -> f64 {
    let Some(t) = m.types.runs.get(category).and_then(|ts| ts.get(name)) else { return z };
    let depth = match size {
        Some(super::Size::Rect { depth, .. }) => depth,
        Some(super::Size::Round { dn }) => t
            .routing
            .as_ref()
            .and_then(|p| p.segment_for(&m.segments(p.carrier), dn).and_then(|(_, s)| s.size(dn).map(|z| z.outer)))
            .unwrap_or(t.depth),
        None if t.round => t.width,
        None => t.depth,
    };
    match justify {
        Justify::Top => z - depth / 2.0,
        Justify::Centre => z,
        Justify::Bottom => z + depth / 2.0,
    }
}

/// The level a run drawn in a section or the 3D view is of: the highest at or below its lowest point, else the lowest.
pub fn level_of(m: &Model, points: &[P3]) -> Option<Id> {
    let z = points.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
    let levels = m.levels();
    levels.iter().rev().find(|(_, l)| l.elevation <= z + TOL).or_else(|| levels.first()).map(|(id, _)| *id)
}

/// Where a free point `q` of a plane lands, drawn from `from` on it: along one of the directions `step` degrees apart
/// (90 with `square`, whatever the distance) where it is within `reach` of it, then a whole 10 mm along; else the nearest
/// 10 mm. The angles and the steps a plan draws in, on a plane at any angle.
pub fn stepped(q: P2, from: Option<P2>, square: bool, step: f64, reach: f64) -> P2 {
    let ten = |x: f64| (x / 10.0).round() * 10.0;
    let free = P2(ten(q.0), ten(q.1));
    let Some(from) = from else { return free };
    let step = if square { 90.0 } else { step };
    let d = q - from;
    let far = d.length();
    if !(1.0..=180.0).contains(&step) || far <= TOL {
        return if square { from } else { free };
    }
    let way = crate::model::heading((d.1.atan2(d.0).to_degrees() / step).round() * step);
    let on = d.dot(way);
    if square || (d - way * on).length() <= reach { from + way * ten(on) } else { free }
}

/// Whether element `id` is one a run of `carrier` is drawn on from: a run of it, or a component with a connector of it.
pub fn of_carrier(m: &Model, id: Id, carrier: Carrier) -> bool {
    match m.elements.get(id) {
        Some(crate::model::Element::Component(c)) => m.component_connectors(c).iter().any(|(v, ..)| v.kind.carrier() == Some(carrier)),
        Some(e) => super::preference::routed(e).is_some_and(|(c, _)| c == carrier),
        None => false,
    }
}

/// The size a run of `carrier` started at `at` on element `id` takes from it (Revit's Inherit Size): the run's, or its
/// connector's nominal one there.
pub fn size_at(m: &Model, id: Id, at: P3, carrier: Carrier) -> Option<super::Size> {
    let near = |p: P3| dot(sub(p, at), sub(p, at)) <= 1.0;
    match m.elements.get(id)? {
        crate::model::Element::Component(c) => {
            let ports = m.ports();
            let index = ports.iter().find_map(|q| match q.end {
                super::ports::End::Connector(i) if q.id == id && q.carrier == carrier && near(q.at) => Some(i),
                _ => None,
            })?;
            m.component_connectors(c).get(usize::from(index)).and_then(|(v, ..)| v.size).map(|dn| super::Size::Round { dn })
        }
        e => super::preference::routed(e).and_then(|(_, r)| r.size),
    }
}

/// Where the line of sight through pixel `at` of `cam` meets the plane `f`, at any angle: none where the view sees the plane
/// edge-on, or in perspective where it is behind the eye there.
pub fn on_frame(cam: &crate::view3d::Camera, at: (f64, f64), f: &crate::workplane::Frame) -> Option<P3> {
    let (a, b) = (cam.point_at(at, 0.0), cam.point_at(at, 1.0));
    let way = unit(sub(b, a));
    let steep = dot(way, f.normal);
    if !steep.is_finite() || steep.abs() < 1e-3 {
        return None;
    }
    let p = add(a, mul(way, dot(sub(f.origin, a), f.normal) / steep));
    let (x, y, z) = cam.project(p);
    ([x, y, z].iter().chain(&p).all(|v| v.is_finite()) && (x - at.0).hypot(y - at.1) < 1.0).then_some(p)
}

/// The edges of run `e` as a front end draws it before it is made: its outline at both ends, and lines along it.
pub fn wire(m: &Model, e: &crate::model::Element) -> Vec<[P3; 2]> {
    let (Some(g), Some(r)) = (m.run_geom(e), e.run()) else { return Vec::new() };
    // Along the ground where it follows it: each stretch as a run of its own.
    if r.follow.is_some() {
        let course = follow::course(m, e).unwrap_or_default();
        let each = |w: &[P3]| w.first().zip(w.get(1)).map(|(a, b)| wire_of(&Geom { a: *a, b: *b, ..g }, r.roll));
        return course.windows(2).filter_map(each).flatten().collect();
    }
    wire_of(&g, r.roll)
}

/// [`wire`] of a straight run of geometry `g`, turned `roll` degrees.
fn wire_of(g: &Geom, roll: f64) -> Vec<[P3; 2]> {
    let d = unit(sub(g.b, g.a));
    let (u, v) = if g.vertical() {
        ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0])
    } else {
        let u = unit([-d[1], d[0], 0.0]);
        (u, crate::view3d::cross(d, u))
    };
    let (sin, cos) = roll.to_radians().sin_cos();
    let (u, v) = (add(mul(u, cos), mul(v, sin)), add(mul(v, cos), mul(u, -sin)));
    let (w, h) = (g.width / 2.0, g.depth / 2.0);
    let ring: Vec<P2> = if g.round {
        (0..16).map(|i| crate::model::heading(f64::from(i) * 22.5) * w).collect()
    } else {
        vec![P2(-w, -h), P2(w, -h), P2(w, h), P2(-w, h)]
    };
    let at = |p: P3, q: P2| add(p, add(mul(u, q.0), mul(v, q.1)));
    let n = ring.len();
    let along = if g.round { 4 } else { 1 };
    let mut lines = Vec::new();
    for (i, &q) in ring.iter().enumerate() {
        let next = ring[(i + 1) % n];
        lines.push([at(g.a, q), at(g.a, next)]);
        lines.push([at(g.b, q), at(g.b, next)]);
        if i % along == 0 {
            lines.push([at(g.a, q), at(g.b, q)]);
        }
    }
    lines
}

/// A section or an elevation to draw runs in: its plane, and how deep into the view a point is.
#[derive(Clone, Copy, Debug)]
pub struct Upright {
    plane: crate::drawing_plane::DrawingPlane,
    into: P3,
    far: Option<f64>,
}

impl Upright {
    /// Section or elevation `view`; none for a plan.
    pub fn of(m: &Model, view: Id) -> Option<Upright> {
        let s = m.section_geometry(view)?;
        let into = s.looking();
        // Whatever the zoom: only how far it sees is read.
        let paper = crate::render::View { angle: 0.0, scale: 0.1, cx: 0.0, cy: 0.0, width: 100, height: 100 };
        let far = crate::render::section_camera(m, view, paper).and_then(|(_, clip)| clip.far);
        Some(Upright { plane: crate::drawing_plane::DrawingPlane::of(m, view)?, into: [into.0, into.1, 0.0], far })
    }

    /// Where a point of the model is seen: along the view's line, and up.
    pub fn seen(&self, p: P3) -> P2 {
        self.plane.project(p)
    }

    /// How far past the view's line a point is, mm; less than 0, in front of it.
    pub fn depth(&self, p: P3) -> f64 {
        dot(sub(p, self.plane.origin), self.into)
    }

    /// The point of the model seen at `q`, `depth` mm past the view's line.
    pub fn point(&self, q: P2, depth: f64) -> P3 {
        add(self.plane.point(q), mul(self.into, depth))
    }

    /// What of `carrier` lies at `q` (`reach` in the view's mm), as [`centre_near`] finds it, of what the view sees: a run that
    /// crosses the view's line is caught where the line cuts it, never in front.
    pub fn centre_near(&self, m: &Model, carrier: Carrier, q: P2, reach: Near) -> Option<Caught> {
        let sees = |a: f64, b: f64| a.max(b) >= -TOL && self.far.is_none_or(|far| a.min(b) <= far + TOL);
        let shown = |id: Id| {
            of_carrier(m, id, carrier)
                && match m.elements.get(id).and_then(|e| m.run_geom(e)) {
                    Some(g) => sees(self.depth(g.a), self.depth(g.b)),
                    None => m.ports().iter().any(|p| p.id == id && sees(self.depth(p.at), self.depth(p.at))),
                }
        };
        let project = |p: P3| Some(self.seen(p)).map(|q| (q.0, q.1));
        let c = centre_near(m, &shown, &project, (q.0, q.1), reach)?;
        if self.depth(c.at) >= -TOL {
            return Some(c);
        }
        let course = m.elements.get(c.id).and_then(|e| follow::course(m, e))?;
        course.windows(2).find_map(|w| {
            let (&from, &to) = (w.first()?, w.get(1)?);
            let (a, b) = (self.depth(from), self.depth(to));
            ((a - b).abs() > TOL && a.min(b) <= 0.0 && a.max(b) >= 0.0).then(|| Caught {
                at: between(from, to, (a / (a - b)).clamp(0.0, 1.0)),
                id: c.id,
                kind: Kind::Nearest,
            })
        })
    }
}

/// The way a level plane's offset is measured.
pub const UP: P3 = [0.0, 0.0, 1.0];

/// `n` a unit vector pointing up where it points down: an offset over a work plane is over it, whichever side it was picked
/// from.
pub fn upward(n: P3) -> P3 {
    let n = unit(n);
    if n[2] < -1e-9 { mul(n, -1.0) } else { n }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Session;
    use serde_json::json;

    fn piped() -> (Session, Id) {
        let mut s = Session::new();
        let r = s.execute("pipe", &json!({"points": [[0, 0, 500], [4000, 0, 500]], "type": "PVC Water", "size": 110})).unwrap();
        let id = r["ids"][0].as_u64().unwrap();
        (s, id)
    }

    #[test]
    fn a_pointer_over_a_pipes_side_lands_on_its_centre_line_in_any_view() {
        let (s, id) = piped();
        let near = Near { point: 10.0, line: 8.0 };
        // From the front (x along, z up the screen) a tenth of a pixel a mm: 50 mm off the axis is over its side.
        let front = |p: P3| Some((p[0] / 10.0, -p[2] / 10.0));
        let hit = centre_near(&s.model, &|_| true, &front, (100.0, -55.0), near).unwrap();
        assert_eq!((hit.id, hit.kind), (id, Kind::Nearest));
        assert!((hit.at[0] - 1000.0).abs() < 1.0 && hit.at[1] == 0.0 && (hit.at[2] - 500.0).abs() < 1e-6, "{hit:?}");
        // Its end and its middle come before the line.
        let end = centre_near(&s.model, &|_| true, &front, (396.0, -54.0), near).unwrap();
        assert_eq!((end.kind, end.at), (Kind::Endpoint, [4000.0, 0.0, 500.0]));
        let mid = centre_near(&s.model, &|_| true, &front, (203.0, -47.0), near).unwrap();
        assert_eq!((mid.kind, mid.at), (Kind::Midpoint, [2000.0, 0.0, 500.0]));
        // Nothing hidden, nothing out of reach.
        assert!(centre_near(&s.model, &|_| false, &front, (100.0, -50.0), near).is_none());
        assert!(centre_near(&s.model, &|_| true, &front, (100.0, -80.0), near).is_none());
    }

    #[test]
    fn a_plan_snaps_a_run_being_drawn_to_centre_lines_only() {
        use crate::snap::{Reach, Snaps, snap};
        let mut s = Session::new();
        s.execute("pipe", &json!({"points": [[0, 0, 500], [4000, 0, 500], [4000, 3000, 500]], "type": "PVC Water", "size": 110})).unwrap();
        let (m, level) = (&s.model, s.model.levels()[0].0);
        let reach = Reach { point: 60.0, line: 60.0 };
        let drawn = Snaps { run_centres: true, ..Snaps::default() };
        let at = |p: P2, o: &Snaps| snap(m, level, p, reach, &[], false, o);
        // The corner of its square end is its side's: another tool takes it, a run's takes the end of the line.
        let corner = P2(2.0, 53.0);
        assert!((at(corner, &Snaps::default()).at.1 - 55.0).abs() < 1e-6);
        let end = at(corner, &drawn);
        assert_eq!((end.at, end.kind), (P2(0.0, 0.0), Kind::Endpoint));
        // Along its side, the point of the line beside the pointer.
        let side = at(P2(1234.0, 50.0), &drawn);
        assert_eq!((side.at, side.kind), (P2(1234.0, 0.0), Kind::Nearest));
        // Round its elbow, never the elbow's outline.
        for (x, y) in [(3950.0, -40.0), (4050.0, 40.0), (3930.0, 50.0)] {
            let f = at(P2(x, y), &drawn);
            assert!(f.at.1.abs() < 1e-6 || (f.at.0 - 4000.0).abs() < 1e-6, "{x}, {y}: {f:?}");
        }
    }

    #[test]
    fn a_second_click_makes_a_run_a_riser_or_both() {
        let from = [0.0, 0.0, 500.0];
        assert_eq!(path(from, [3000.0, 0.0, 500.0], UP, 0.0), Some(vec![from, [3000.0, 0.0, 500.0]]));
        assert_eq!(path(from, from, UP, 0.0), None, "the same point at the same offset");
        assert_eq!(path(from, [0.0, 0.0, 1500.0], UP, 0.0), Some(vec![from, [0.0, 0.0, 1500.0]]), "the same point, the offset changed");
        assert_eq!(path(from, [3000.0, 0.0, 1500.0], UP, 0.0), Some(vec![from, [0.0, 0.0, 1500.0], [3000.0, 0.0, 1500.0]]));
        assert_eq!(path(from, [3000.0, 0.0, 500.0], UP, 2.0), Some(vec![from, [3000.0, 0.0, 440.0]]), "falling 2 %");
        // On a plane leaning 45°, the offset is measured square to it.
        let n = unit([0.0, -1.0, 1.0]);
        let to = add([1000.0, 0.0, 0.0], mul(n, 100.0));
        let made = path([0.0; 3], to, n, 0.0).unwrap();
        assert_eq!(made.len(), 3);
        assert!((made[1][2] - 70.711).abs() < 1e-3 && (made[1][1] + 70.711).abs() < 1e-3, "{made:?}");
    }

    #[test]
    fn a_run_starts_at_the_height_of_the_centre_line_it_is_clicked_on() {
        let (s, _) = piped();
        let level = s.model.levels()[0].0;
        assert_eq!(height_at(&s.model, level, P2(1000.0, 0.0), Carrier::Pipe, 2700.0), Some(500.0));
        assert_eq!(height_at(&s.model, level, P2(4000.0, 0.0), Carrier::Pipe, 2700.0), Some(500.0));
        assert_eq!(height_at(&s.model, level, P2(1000.0, 200.0), Carrier::Pipe, 2700.0), None);
        assert_eq!(height_at(&s.model, level, P2(1000.0, 0.0), Carrier::Duct, 2700.0), None);
    }

    #[test]
    fn a_free_point_lands_on_the_angles_and_the_steps_of_its_plane() {
        let o = Some(P2(0.0, 0.0));
        assert_eq!(stepped(P2(1003.0, 14.0), o, false, 45.0, 20.0), P2(1000.0, 0.0));
        assert_eq!(stepped(P2(1003.0, 214.0), o, false, 45.0, 20.0), P2(1000.0, 210.0));
        let up = stepped(P2(300.0, 904.0), o, true, 45.0, 20.0);
        assert!(up.dist(P2(0.0, 900.0)) < 1e-6, "{up:?}");
        assert_eq!(stepped(P2(1003.0, 214.0), None, false, 45.0, 20.0), P2(1000.0, 210.0));
    }

    #[test]
    fn a_riser_carries_its_trays_width_across_the_way_it_runs() {
        for (to, roll) in [([1000, 0], 90.0), ([-1000, 0], 270.0), ([0, 1000], 180.0), ([0, -1000], 0.0)] {
            let mut s = Session::new();
            let points = json!([[0, 0, 500], [to[0], to[1], 500], [to[0], to[1], 1500]]);
            let r = s.execute("cable_tray", &json!({"points": points, "type": "Perforated 300 x 100"})).unwrap();
            let riser = s.model.elements.get(r["ids"][1].as_u64().unwrap()).unwrap().run().unwrap().clone();
            assert_eq!(riser.roll, roll, "running to {to:?}");
            // Drawn by itself from the run's end, the same.
            let mut t = Session::new();
            t.execute("cable_tray", &json!({"points": [[0, 0, 500], [to[0], to[1], 500]], "type": "Perforated 300 x 100"})).unwrap();
            let up = json!([[to[0], to[1], 500], [to[0], to[1], 1500]]);
            let r = t.execute("cable_tray", &json!({"points": up, "type": "Perforated 300 x 100"})).unwrap();
            assert_eq!(t.model.elements.get(r["ids"][0].as_u64().unwrap()).unwrap().run().unwrap().roll, roll, "{to:?} by itself");
        }
    }
}
