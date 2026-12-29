//! What Tag All takes in a section or an elevation (issue 894): of what lies in the view, only what a reader of it can see. The
//! view's own hidden-line picture says what stands in front of what, so whatever hides an element there (a wall, a column, a
//! linked building, but nothing the view turns off) hides it from Tag All too.

use crate::geom::P2;
use crate::ids::{Id, Key};
use crate::model::{Element, Model, Section};
use crate::render::{self, SectionWork};
use crate::view3d::{Camera, Image};
use std::collections::BTreeSet;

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
    let sight = Sight { m, v: &v, cam, shown: picture.elements_shown(), picture };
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
    v: &'a Section,
    cam: Camera,
    picture: Image,
    /// The elements that show somewhere in the picture.
    shown: BTreeSet<Id>,
}

impl Sight<'_> {
    fn sees(&self, id: Id) -> bool {
        let Some(at) = self.m.tag_point(id) else { return false };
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
