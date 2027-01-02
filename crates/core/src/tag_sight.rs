//! Where a tag points in a section or an elevation ([`Model::tag_point_in`]): at its element's middle, or, where the view has
//! only a part of the element (a long wall it cuts, a slab past its crop), at the middle of that part.
//!
//! And what Tag All takes there (issue 894): of what lies in the view, only what a reader of it can see. The
//! view's own hidden-line picture says what stands in front of what, so whatever hides an element there (a wall, a column, a
//! linked building, but nothing the view turns off) hides it from Tag All too.

use crate::geom::{self, P2};
use crate::ids::{Guid, Id, Key};
use crate::model::{Element, Model, Section, TOL};
use crate::render::{self, SectionWork};
use crate::view3d::{Camera, Image};
use crate::walls;
use std::collections::BTreeSet;

impl Model {
    /// Where a tag of `host` points in section or elevation `view` (or a detail of one), x, y and z: at its
    /// [`Model::tag_point`] where the view has that between its line's ends, its near and far clips and its crop's heights;
    /// else, of a wall, a column, a footing, a run, a floor, a ceiling or a roof, at the middle of what the view has of it, at
    /// the point's own place along the line, or height, where the view has something of it there. None where it has nothing.
    pub fn tag_point_in(&self, view: impl Key, host: impl Key) -> Option<[f64; 3]> {
        let id = self.elements.id(host)?;
        let volume = Volume::of(&self.section_geometry(view)?)?;
        let point = self.tag_point(id)?;
        if volume.holds(point) {
            return Some(point);
        }
        let e = self.elements.get(id)?;
        // A run's line itself, which may climb across the view.
        if let Some(p) = self.run_geom(e).and_then(|g| volume.middle_of(g.a, g.b)) {
            return Some(p);
        }
        let q = volume.middle_in(&self.covered(e), P2(point[0], point[1]))?;
        let (lo, hi) = (self.stands(e, q).into_iter())
            .map(|(lo, hi)| volume.crop.map_or((lo, hi), |[a, b]| (lo.max(a), hi.min(b))))
            .filter(|(lo, hi)| hi - lo > 1e-6)
            .max_by(|a, b| (a.1 - a.0).total_cmp(&(b.1 - b.0)))?;
        let z = if (lo..=hi).contains(&point[2]) { point[2] } else { lo + (hi - lo) / 2.0 };
        [q.0, q.1, z].iter().all(|v| v.is_finite()).then_some([q.0, q.1, z])
    }

    /// What `e` covers in plan, its outline and the holes in it; nothing of what a view has the middle of or doesn't tag.
    fn covered(&self, e: &Element) -> Vec<Vec<P2>> {
        fn holed<'a>(outline: Vec<P2>, holes: impl Iterator<Item = &'a Vec<P2>>) -> Vec<Vec<P2>> {
            std::iter::once(outline).chain(holes.cloned()).collect()
        }
        match e {
            Element::Wall(w) => vec![walls::square_outline(self, w)],
            Element::Column(_) | Element::StructuralColumn(_) | Element::Footing(_) => vec![self.column_outline(e)],
            Element::Floor(f) => holed(f.boundary.clone(), f.openings.iter()),
            Element::Ceiling(c) => holed(c.boundary.clone(), c.openings.iter()),
            Element::Roof(r) => holed(self.roof_outline(r), r.holes()),
            _ => self.run_geom(e).map(|g| vec![g.footprint()]).unwrap_or_default(),
        }
    }

    /// From how low to how high `e` stands over `q`, a point [`Model::covered`]: in more than one stretch where a wall's
    /// profile leaves a hole there.
    fn stands(&self, e: &Element, q: P2) -> Vec<(f64, f64)> {
        match e {
            Element::Wall(w) => {
                let (s, _) = walls::Axis::of(w).project(q);
                if w.profile.is_empty() {
                    return vec![(walls::base_at(self, w, s), walls::top_at(self, w, s))];
                }
                let base = self.own_base(w);
                walls::profile::heights_at(w, s).into_iter().map(|(lo, hi)| (base + lo, base + hi)).collect()
            }
            Element::Column(_) | Element::StructuralColumn(_) | Element::Footing(_) => vec![self.column_span(e)],
            Element::Floor(f) => {
                let (top, thick) = (self.floor_top(f).at(q), self.types.floor.get(&f.type_name).map_or(0.0, |t| t.thickness));
                vec![(top - thick, top)]
            }
            Element::Ceiling(c) => {
                let thick = self.types.ceiling.get(&c.type_name).map_or(0.0, |t| t.thickness);
                self.ceiling_under(c, q).map(|under| (under.at(q), under.at(q) + thick)).into_iter().collect()
            }
            Element::Roof(r) => {
                let thick = self.types.roof.get(&r.type_name).map_or(0.0, |t| t.thickness);
                let over = |loops: &[Vec<P2>]| loops.iter().filter(|l| geom::contains(l, q)).count() % 2 == 1;
                let face = self.roof_faces(r).ok().and_then(|faces| faces.into_iter().find(|(loops, _)| over(loops)));
                face.map(|(_, under)| (under.at(q), under.at(q) + thick)).into_iter().collect()
            }
            _ => {
                let Some(g) = self.run_geom(e) else { return Vec::new() };
                if g.vertical() {
                    return vec![(g.a[2].min(g.b[2]), g.a[2].max(g.b[2]))];
                }
                let t = geom::param_on_segment(q, P2(g.a[0], g.a[1]), P2(g.b[0], g.b[1])).clamp(0.0, 1.0);
                let z = g.a[2] + (g.b[2] - g.a[2]) * t;
                vec![(z - g.half(), z + g.half())]
            }
        }
    }
}

/// What a section or an elevation shows the model through: along its line, past it between its clips, and up its crop.
struct Volume {
    start: P2,
    along: P2,
    looking: P2,
    length: f64,
    near: f64,
    far: f64,
    crop: Option<[f64; 2]>,
}

impl Volume {
    fn of(v: &Section) -> Option<Volume> {
        let length = v.start.dist(v.end);
        (length > TOL).then(|| Volume {
            start: v.start,
            along: (v.end - v.start).unit(),
            looking: v.looking(),
            length,
            near: v.near.unwrap_or(0.0),
            far: v.depth.unwrap_or(f64::INFINITY),
            crop: v.crop,
        })
    }

    /// Point `p` of a plan in the view's terms: how far along its line, and how far past it.
    fn place(&self, p: P2) -> P2 {
        P2((p - self.start).dot(self.along), (p - self.start).dot(self.looking))
    }

    fn holds(&self, [x, y, z]: [f64; 3]) -> bool {
        let P2(along, past) = self.place(P2(x, y));
        (-TOL..=self.length + TOL).contains(&along)
            && past >= self.near - TOL
            && past <= self.far + TOL
            && self.crop.is_none_or(|[lo, hi]| (lo - TOL..=hi + TOL).contains(&z))
    }

    /// The middle of what the view has of the line from `a` to `b`. None where it has nothing of it.
    fn middle_of(&self, a: [f64; 3], b: [f64; 3]) -> Option<[f64; 3]> {
        let terms = |p: [f64; 3]| {
            let q = self.place(P2(p[0], p[1]));
            [q.0, q.1, p[2]]
        };
        let [lo, hi] = self.crop.unwrap_or([f64::NEG_INFINITY, f64::INFINITY]);
        let sides = [(0.0, self.length), (self.near, self.far), (lo, hi)];
        let part = terms(a).into_iter().zip(terms(b)).zip(sides).try_fold((0.0, 1.0), |part, ((a, b), side)| between(a, b, side, part));
        let (from, to) = part.filter(|(from, to)| to - from > 1e-9)?;
        Some(std::array::from_fn(|i| a[i] + (b[i] - a[i]) * (from + to) / 2.0))
    }

    /// Of `rings`, an outline in plan and the holes in it, the middle of what the view has between its line's ends and its
    /// clips, the widest of it along the line; at `own`'s place along the line where the view has something of it there.
    fn middle_in(&self, rings: &[Vec<P2>], own: P2) -> Option<P2> {
        let rings: Vec<Vec<P2>> = rings.iter().map(|r| r.iter().map(|p| self.place(*p)).collect()).collect();
        // Just inside the clips: what only touches one isn't in the view.
        let inset = TOL.min((self.far - self.near).max(0.0) / 2.0);
        let (near, far) = (self.near + inset, self.far - inset);
        // All of the line that has an edge over it between the clips, or runs inside at the near one.
        let mut spans = across(&rings, near, |p| (p.1, p.0));
        for (a, b) in rings.iter().flat_map(|r| geom::ring_edges(r)) {
            if let Some((from, to)) = between(a.1, b.1, (near, far), (0.0, 1.0)) {
                let (p, q) = (a.0 + (b.0 - a.0) * from, a.0 + (b.0 - a.0) * to);
                spans.push((p.min(q), p.max(q)));
            }
        }
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut joined: Vec<(f64, f64)> = Vec::new();
        for (from, to) in spans {
            match joined.last_mut() {
                Some(last) if from <= last.1 + 1e-6 => last.1 = last.1.max(to),
                _ => joined.push((from, to)),
            }
        }
        let shown = joined.into_iter().map(|(from, to)| (from.max(0.0), to.min(self.length))).filter(|(from, to)| to - from > TOL);
        let shown: Vec<(f64, f64)> = shown.collect();
        let own = self.place(own).0;
        let at = if shown.iter().any(|(from, to)| (*from..=*to).contains(&own)) {
            own
        } else {
            shown.iter().max_by(|a, b| (a.1 - a.0).total_cmp(&(b.1 - b.0))).map(|(from, to)| (from + to) / 2.0)?
        };
        let past = (across(&rings, at, |p| (p.0, p.1)).into_iter())
            .map(|(from, to)| (from.max(near), to.min(far)))
            .find(|(from, to)| from <= to)
            .map_or(near, |(from, to)| (from + to) / 2.0);
        Some(self.start + self.along * at + self.looking * past)
    }
}

/// Of the stretch `part` of the way from `a` to `b`, what lies between `lo` and `hi`. None where nothing does.
fn between(a: f64, b: f64, (lo, hi): (f64, f64), (from, to): (f64, f64)) -> Option<(f64, f64)> {
    if (b - a).abs() < 1e-9 {
        return (lo..=hi).contains(&a).then_some((from, to));
    }
    let (p, q) = ((lo - a) / (b - a), (hi - a) / (b - a));
    let (from, to) = (from.max(p.min(q)), to.min(p.max(q)));
    (from <= to).then_some((from, to))
}

/// Where a straight line runs inside `rings` (an outline and the holes in it), from and to, in order: the line that has `at`
/// for the first of the two measures `of` takes of a point, in the second.
fn across(rings: &[Vec<P2>], at: f64, of: impl Fn(P2) -> (f64, f64)) -> Vec<(f64, f64)> {
    let mut cuts: Vec<f64> = (rings.iter().flat_map(|r| geom::ring_edges(r)))
        .map(|(a, b)| (of(a), of(b)))
        .filter(|(a, b)| (a.0 <= at) != (b.0 <= at))
        .map(|(a, b)| a.1 + (b.1 - a.1) * (at - a.0) / (b.0 - a.0))
        .collect();
    cuts.sort_by(f64::total_cmp);
    cuts.as_chunks::<2>().0.iter().map(|[a, b]| (*a, *b)).collect()
}

/// The picture's size, px: a sample of a window lands within a few centimetres on a building a hundred metres long.
const PICTURE: (u32, u32) = (1600, 1200);
/// A door or window is looked at in this many places across it and up it, and seen when at least one in `ENOUGH` of them is.
const ACROSS: i32 = 6;
const ENOUGH: usize = 4;
/// What may stand this far in front of an element's own front and not hide it, mm: its trim, a sill, a picture's rounding.
const TRIM: f64 = 60.0;
/// A door or window is edge-on when its wall runs within 15 degrees of the way the view looks: the sine of it.
const EDGE_ON: f64 = 0.258_819;

/// Those of `among` (what `view`'s line, clips and crop hold: [`Model::tag_seen_in`]) that section or elevation `view` shows a
/// reader: a door or a window seen face-on, at least a quarter of it with nothing in front; anything else with some of it in
/// the view's picture, or the middle of it with nothing in front. What has no body to hide (a room) stays.
pub(crate) fn in_sight(m: &Model, view: impl Key, among: &[Id]) -> Vec<Id> {
    let Some(v) = m.section_geometry(view) else { return Vec::new() };
    let face_on: Vec<Id> = among.iter().copied().filter(|id| !edge_on(m, &v, *id)).collect();
    if face_on.is_empty() {
        return face_on;
    }
    let work = SectionWork::new(m);
    let pixels = render::section_fit_with(m, &work, view, PICTURE.0, PICTURE.1);
    let (Some((cam, _)), Some(picture)) =
        (render::section_camera(m, view, pixels), render::section_picture_in(m, &work, view, pixels, &[]))
    else {
        return face_on;
    };
    let sight = Sight { m, view: m.guid(view), v: &v, cam, shown: picture.elements_shown(), picture };
    face_on.into_iter().filter(|id| sight.sees(*id)).collect()
}

/// Whether `id` is a door or a window in a wall that runs the way `v` looks, so the view has only its jamb to show.
fn edge_on(m: &Model, v: &Section, id: Id) -> bool {
    let Some(Element::Door(o) | Element::Window(o)) = m.elements.get(id) else { return false };
    let along = (v.end - v.start).unit();
    m.opening_placement(o).is_some_and(|p| P2(p.axes[0][0], p.axes[0][1]).dot(along).abs() < EDGE_ON)
}

struct Sight<'a> {
    m: &'a Model,
    view: Guid,
    v: &'a Section,
    cam: Camera,
    picture: Image,
    /// The elements that show somewhere in the picture.
    shown: BTreeSet<Id>,
}

impl Sight<'_> {
    fn sees(&self, id: Id) -> bool {
        let Some(at) = self.m.tag_point_in(self.view, id) else { return false };
        match self.m.elements.get(id) {
            Some(e @ (Element::Door(o) | Element::Window(o))) => {
                let (Some(p), Some(t)) = (self.m.opening_placement(o), self.m.opening_type(e)) else { return false };
                let ahead = self.m.wall(o.host).map_or(0.0, |w| self.m.thickness(w) / 2.0) + TRIM;
                let step = |k: i32, size: f64| (f64::from(2 * k + 1) / f64::from(2 * ACROSS) - 0.5) * size;
                let clear = (0..ACROSS * ACROSS)
                    .filter(|k| {
                        let (a, b) = (step(k % ACROSS, t.width), step(k / ACROSS, t.height));
                        self.open(id, std::array::from_fn(|i| at[i] + p.axes[0][i] * a + p.axes[2][i] * b), ahead)
                    })
                    .count();
                clear * ENOUGH >= (ACROSS * ACROSS) as usize
            }
            _ if self.shown.contains(&id) => true,
            _ => {
                let crate::bounds::Bounds::Box([lo, hi]) = crate::bounds::primitive(self.m, id) else { return true };
                // Cut by the view's line, it is drawn there whatever the picture past the line shows.
                let past = |x: f64, y: f64| (P2(x, y) - self.v.start).dot(self.v.looking()) - self.v.near.unwrap_or(0.0);
                let corners = [past(lo[0], lo[1]), past(lo[0], hi[1]), past(hi[0], lo[1]), past(hi[0], hi[1])];
                let front = corners.iter().copied().fold(f64::INFINITY, f64::min);
                front <= 0.0 || self.open(id, at, (past(at[0], at[1]) - front).max(0.0) + TRIM)
            }
        }
    }

    /// Whether the picture has nothing in front of point `p` of element `id` but the element itself, and what is within `ahead`
    /// mm of it.
    fn open(&self, id: Id, p: [f64; 3], ahead: f64) -> bool {
        let (x, y, _) = self.cam.project(p);
        if self.picture.pick(x, y) == Some(id) {
            return true;
        }
        let past = |q: [f64; 3]| P2(q[0], q[1]).dot(self.v.looking());
        self.picture.point(&self.cam, x, y).is_none_or(|front| past(front) >= past(p) - ahead)
    }
}
