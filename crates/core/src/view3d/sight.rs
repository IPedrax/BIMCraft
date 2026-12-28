//! How a view sees a line of the model, for the tools that pick an edge by the view's camera (Fascia, Gutter, Downspout): a 3D
//! view by its camera alone; a section or an elevation, which looks level, cut to what it shows, and never an edge seen end on
//! or from behind.

use super::{Camera, Clip, P3};
use crate::geom::P2;
use crate::model::TOL;

/// How square to the view's line of sight (its cosine) an edge must stand to face it: less, and it is seen end on.
const FACING: f64 = 0.01;

/// A view's camera, and what a section or an elevation keeps of what it sees (none for a 3D view).
#[derive(Clone, Copy, Debug)]
pub struct Sight {
    cam: Camera,
    clip: Option<Clip>,
}

impl From<&Camera> for Sight {
    fn from(cam: &Camera) -> Self {
        Sight { cam: *cam, clip: None }
    }
}

impl From<(Camera, Clip)> for Sight {
    fn from((cam, clip): (Camera, Clip)) -> Self {
        Sight { cam, clip: Some(clip) }
    }
}

impl Sight {
    /// The pixel a point of the model shows at, and how near the eye it is ([`Camera::project`]), shown or not.
    pub fn project(&self, p: P3) -> (f64, f64, f64) {
        self.cam.project(p)
    }

    /// The point of the model a pixel shows at a nearness [`Self::project`] gave ([`Camera::point_at`]).
    pub fn point_at(&self, at: (f64, f64), near: f64) -> P3 {
        self.cam.point_at(at, near)
    }

    /// Whether it is a section's or an elevation's, which shows only part of what is before it.
    pub fn is_cut(&self) -> bool {
        self.clip.is_some()
    }

    /// The same view with nothing cut from it and every edge taken, as the 3D view takes them.
    pub fn uncut(&self) -> Sight {
        Sight { clip: None, ..*self }
    }

    /// The line `ends` on screen, each end its pixel and its nearness ([`Camera::project`]): the part of it a section or an
    /// elevation shows. None where it shows none.
    pub fn line(&self, ends: [P3; 2]) -> Option<[(f64, f64, f64); 2]> {
        let [p, q] = ends.map(|p| self.cam.project(p));
        if ![p.0, p.1, p.2, q.0, q.1, q.2].iter().all(|v| v.is_finite()) {
            return None;
        }
        let Some(clip) = self.clip else { return Some([p, q]) };
        let (mut from, mut to) = (0.0_f64, 1.0_f64);
        let near = clip.near + TOL;
        let far = clip.far.map_or(f64::NEG_INFINITY, |far| clip.near - far - TOL);
        for (a, b, (low, high)) in [(p.0, q.0, clip.x), (p.1, q.1, clip.y), (p.2, q.2, (far, near))] {
            let run = b - a;
            if run.abs() < 1e-9 {
                if a < low || a > high {
                    return None;
                }
                continue;
            }
            let (t, u) = ((low - a) / run, (high - a) / run);
            (from, to) = (from.max(t.min(u)), to.min(t.max(u)));
        }
        if from >= to {
            return None;
        }
        let at = |t: f64| (p.0 + (q.0 - p.0) * t, p.1 + (q.1 - p.1) * t, p.2 + (q.2 - p.2) * t);
        Some([at(from), at(to)])
    }

    /// Whether an edge whose outer side looks along `outward` in plan shows that side to a section or an elevation: a roof's far
    /// eave, which the roof itself hides, doesn't. A 3D view takes every edge.
    pub fn faces(&self, outward: P2) -> bool {
        let (sin, cos) = self.cam.azimuth.to_radians().sin_cos();
        self.clip.is_none() || outward.dot(P2(cos, sin)) > FACING
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Element;
    use serde_json::{Value, json};

    /// A view looking north from y = 0, 1 px to 10 mm, 800 x 600 px about (0, 0, 0).
    fn sight(clip: Clip) -> Sight {
        let cam =
            Camera { azimuth: -90.0, elevation: 0.0, scale: 0.1, target: [0.0; 3], width: 800, height: 600, lens: None, oblique: None };
        Sight::from((cam, clip))
    }
    const ALL: (f64, f64) = (f64::NEG_INFINITY, f64::INFINITY);

    #[test]
    fn a_level_view_gives_the_part_of_a_line_it_shows() {
        let open = sight(Clip { near: 0.0, far: None, x: ALL, y: ALL });
        let line = [[-1000.0, 2000.0, 500.0], [1000.0, 2000.0, 500.0]];
        let [a, b] = open.line(line).unwrap();
        assert!((a.0 - 300.0).abs() < 1e-6 && (b.0 - 500.0).abs() < 1e-6 && (a.1 - 250.0).abs() < 1e-6, "{a:?} {b:?}");
        // Behind the eye, past the far clip.
        assert!(open.line(line.map(|p| [p[0], -2000.0, p[2]])).is_none());
        assert!(sight(Clip { near: 0.0, far: Some(1000.0), x: ALL, y: ALL }).line(line).is_none());
        // Cropped at the picture's middle column.
        let [a, b] = sight(Clip { near: 0.0, far: None, x: (400.0, 800.0), y: ALL }).line(line).unwrap();
        assert!((a.0 - 400.0).abs() < 1e-6 && (b.0 - 500.0).abs() < 1e-6, "{a:?} {b:?}");
    }

    #[test]
    fn only_an_edge_looking_at_a_level_view_faces_it() {
        let level = sight(Clip { near: 0.0, far: None, x: ALL, y: ALL });
        assert!(level.faces(P2(0.0, -1.0)) && level.faces(P2(0.7, -0.7)));
        assert!(!level.faces(P2(0.0, 1.0)) && !level.faces(P2(1.0, 0.0)));
        assert!(level.uncut().faces(P2(0.0, 1.0)), "a 3D view takes every edge");
    }

    #[test]
    fn a_section_offers_only_the_eaves_it_shows_that_face_it() {
        let mut s = crate::engine::Session::default();
        s.execute("roof", &json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "slope": 30})).unwrap();
        // What a click on the south eave's place in a section takes: of the fascia's, of the gutter's, and with the roof hidden.
        let mut look = |params: Value| {
            let id = s.execute("section", &params).unwrap()["id"].as_u64().unwrap();
            let view = crate::render::View { scale: 0.1, cx: 5000.0, cy: 3000.0, width: 1200, height: 800, angle: 0.0 };
            let sight: Sight = crate::render::section_camera(&s.model, id, view).unwrap().into();
            let Some((_, Element::Roof(r))) = s.model.elements.iter().find(|(_, e)| matches!(e, Element::Roof(_))) else { panic!() };
            let (x, y, _) = sight.project([4000.0, 0.0, s.model.roof_eave_height(r)]);
            let at = |x, shown: &dyn Fn(u64) -> bool| crate::fascia::eave_at(&s.model, sight, (x, y), 8.0, shown).map(|(_, k, _)| k);
            let gutter = crate::gutter::host_at(&s.model, sight, (x, y), 8.0, &|_| true).map(|(_, k, ..)| k);
            (at(x, &|_| true), gutter, at(x, &|_| false))
        };
        // From the south, the south eave, though the north one is on the same line; hidden in the view, none.
        assert_eq!(look(json!({"start": [-1000, -2000], "end": [9000, -2000]})), (Some(0), Some(0), None));
        // From the middle, the south one is behind and the north one turned away.
        assert_eq!(look(json!({"start": [-1000, 3000], "end": [9000, 3000]})).0, None);
        // Nearer than the roof is deep: the eave past the far clip isn't shown.
        assert_eq!(look(json!({"start": [-1000, -2000], "end": [9000, -2000], "depth": 1000})).0, None);
    }

    #[test]
    fn of_two_wings_eaves_on_one_line_the_nearer_is_taken() {
        let mut s = crate::engine::Session::default();
        for y in [5000.0, 0.0, 9000.0] {
            let boundary = [[0.0, y], [8000.0, y], [8000.0, y + 3000.0], [0.0, y + 3000.0]];
            s.execute("roof", &json!({"boundary": boundary, "slope": 30})).unwrap();
        }
        let wing = |s: &crate::engine::Session, y: f64| {
            let on = |e: &Element| matches!(e, Element::Roof(r) if r.edges().next().is_some_and(|(a, _)| (a.1 - y).abs() < 1.0));
            s.model.elements.iter().find(|(_, e)| on(e)).map(|(id, _)| *id)
        };
        // Past the first wing, and with it all in view.
        for (from, taken) in [(-2000.0, 0.0), (4000.0, 5000.0)] {
            let id = s.execute("section", &json!({"start": [-1000, from], "end": [9000, from]})).unwrap()["id"].as_u64().unwrap();
            let view = crate::render::View { scale: 0.1, cx: 5000.0, cy: 3000.0, width: 1200, height: 800, angle: 0.0 };
            let sight: Sight = crate::render::section_camera(&s.model, id, view).unwrap().into();
            let Some(Element::Roof(r)) = s.model.elements.get(wing(&s, taken).unwrap()) else { panic!() };
            let (x, y, _) = sight.project([4000.0, taken, s.model.roof_eave_height(r)]);
            let on = crate::fascia::eave_at(&s.model, sight, (x, y), 8.0, &|_| true).map(|(id, k, _)| (id, k));
            assert_eq!(on, wing(&s, taken).map(|id| (id, 0)), "from {from}");
            assert_eq!(crate::gutter::host_at(&s.model, sight, (x, y), 8.0, &|_| true).map(|(id, k, ..)| (id, k)), on);
        }
    }

    #[test]
    fn an_eave_faces_the_view_whichever_way_the_roof_was_drawn_round() {
        let outer = [[0.0, 0.0], [12000.0, 0.0], [12000.0, 12000.0], [0.0, 12000.0]];
        let inner = [[4000.0, 4000.0], [8000.0, 4000.0], [8000.0, 8000.0], [4000.0, 8000.0]];
        let back = |ring: [[f64; 2]; 4]| [ring[3], ring[2], ring[1], ring[0]];
        for (boundary, courtyard) in [(outer, inner), (back(outer), inner), (outer, back(inner)), (back(outer), back(inner))] {
            let mut s = crate::engine::Session::new();
            s.execute("roof", &json!({"boundary": boundary, "courtyards": [courtyard], "slope": 30})).unwrap();
            // From the south the south eave, from inside the courtyard its north one: never the far side's or the one behind.
            for (from, taken) in [(-2000.0, 0.0), (6000.0, 8000.0)] {
                let id = s.execute("section", &json!({"start": [-1000, from], "end": [13000, from]})).unwrap()["id"].as_u64().unwrap();
                let view = crate::render::View { scale: 0.1, cx: 7000.0, cy: 3000.0, width: 1600, height: 800, angle: 0.0 };
                let sight: Sight = crate::render::section_camera(&s.model, id, view).unwrap().into();
                let Some((rid, Element::Roof(r))) = s.model.elements.iter().find(|(_, e)| matches!(e, Element::Roof(_))) else { panic!() };
                let z = s.model.roof_eave_height(r);
                let (x, y, _) = sight.project([6000.0, taken, z]);
                let on = |k: Option<usize>| k.and_then(|k| r.edges().nth(k)).map(|(a, b)| (a.1, b.1));
                let fascia = crate::fascia::eave_at(&s.model, sight, (x, y), 8.0, &|_| true).map(|(_, k, _)| k);
                assert_eq!(on(fascia), Some((taken, taken)), "from {from}, {boundary:?} {courtyard:?}");
                let gutter = crate::gutter::host_at(&s.model, sight, (x, y), 8.0, &|_| true).map(|(_, k, ..)| k);
                assert_eq!(on(gutter), Some((taken, taken)), "from {from}, {boundary:?} {courtyard:?}");
                let rid = *rid;
                if from < 0.0 {
                    s.execute("gutter", &json!({"roof": rid, "type": "Half Round 5 in"})).unwrap();
                }
                let at = crate::downspout::pick(&s.model, sight, (x, y), 20.0, &|_| true).map(|(_, at)| at.1);
                assert!(at.is_some_and(|y| (y - taken).abs() < 500.0), "from {from}: {at:?}");
            }
        }
    }
}
