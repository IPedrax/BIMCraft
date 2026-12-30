//! Door (DR) and Window (WN) in the 3D view, in sections and in elevations: the wall under the cursor takes the opening where the
//! cursor is on it, and its shadow shows there before the click: the box it would fill in the wall, as wide and tall as its type
//! and as deep as the wall, drawn over the picture (nothing is made again for it, so the view never waits on the cursor). A
//! click places it with the same parameters, as one `door` or `window` command; a door's hinge and a window's face are the
//! plan's (Space flips them). In the 3D view its sill is its type's. A section or an elevation says how high: a door stands on
//! the story the cursor is on, a window about the cursor, level with a neighbour's head or sill near it (`opening_heights`),
//! and its shadow says its sill and its head. Only a wall that faces the view takes one there.

use super::by_camera::{Aim, On};
use super::*;
use bimcraft_core::model::Element;
use bimcraft_core::opening_heights::{self, Stand};
use bimcraft_core::view3d::Sight;
use bimcraft_core::walls::{self, Axis};
use serde_json::Value;

/// The colour of a shadow of what a click would make: a grey-blue, filled faintly, edged stronger.
pub(super) const SHADOW: Color32 = Color32::from_rgb(70, 120, 190);

/// The opening a click would make: what `door` or `window` would be given, and the eight corners of the box it
/// would fill (the near face's four, then the far face's), where it can say.
pub(crate) struct OpeningAim {
    pub(crate) params: Value,
    pub(crate) ghost: Option<[P3; 8]>,
    /// Where on the wall the cursor is, in the model's axes: what picks a curtain wall's panel.
    pub(crate) at: [f64; 3],
    /// The section or the elevation it was aimed at in; none, the 3D view.
    view: Option<Id>,
    /// How it stands where a section or an elevation set its height.
    pub(crate) stand: Option<Stand>,
}

impl OpeningAim {
    /// Whether pixel `at` is within `reach` of its shadow, or of where the pointer was last on its wall.
    fn is_by(&self, sight: &Sight, at: (f64, f64), reach: f64) -> bool {
        let to = |q: &P3| {
            let (x, y, _) = sight.project(*q);
            (x, y)
        };
        let far = |lo: (f64, f64), hi: (f64, f64)| {
            let off = |v: f64, lo: f64, hi: f64| (lo - v).max(v - hi).max(0.0);
            off(at.0, lo.0, hi.0).hypot(off(at.1, lo.1, hi.1))
        };
        let last = to(&self.at);
        let shadow = self
            .ghost
            .iter()
            .flatten()
            .map(to)
            .map(|q| (q, q))
            .reduce(|(lo, hi), (q, _)| ((lo.0.min(q.0), lo.1.min(q.1)), (hi.0.max(q.0), hi.1.max(q.1))));
        far(last, last) <= reach || shadow.is_some_and(|(lo, hi)| far(lo, hi) <= reach)
    }
}

/// What [`opening_heights::heights`] found, in which view of which model.
pub(crate) struct Heights {
    model: std::sync::Weak<Model>,
    view: Id,
    found: opening_heights::Heights,
}

/// A box's twelve edges, by its corners as [`OpeningAim::ghost`] has them.
const EDGES: [(usize, usize); 12] = [(0, 1), (1, 2), (2, 3), (3, 0), (4, 5), (5, 6), (6, 7), (7, 4), (0, 4), (1, 5), (2, 6), (3, 7)];
/// Its six faces.
const FACES: [[usize; 4]; 6] = [[0, 1, 2, 3], [4, 5, 6, 7], [0, 1, 5, 4], [1, 2, 6, 5], [2, 3, 7, 6], [3, 0, 4, 7]];

/// A box drawn as a shadow: its faces filled faintly, its edges over them.
pub(super) fn paint_ghost(p: &egui::Painter, corners: &[P3; 8], screen: &dyn Fn(P3) -> Pos2) {
    let at: Vec<Pos2> = corners.iter().map(|q| screen(*q)).collect();
    if at.iter().any(|q| !q.is_finite()) {
        return;
    }
    let fill = Color32::from_rgba_unmultiplied(SHADOW.r(), SHADOW.g(), SHADOW.b(), 46);
    for f in FACES {
        p.add(egui::Shape::convex_polygon(f.iter().map(|i| at[*i]).collect(), fill, Stroke::NONE));
    }
    for (a, b) in EDGES {
        p.line_segment([at[a], at[b]], Stroke::new(1.5, SHADOW));
    }
}

/// The shadow of the component a click of Pick New Host would leave: its box, and a mark at its insertion point.
pub(super) fn paint_component(p: &egui::Painter, ghost: &crate::rehost::Ghost, screen: &dyn Fn(P3) -> Pos2) {
    if let Some(corners) = &ghost.corners {
        paint_ghost(p, corners, screen);
    }
    let at = screen(ghost.at);
    if at.is_finite() {
        let diamond = [vec2(0.0, -6.0), vec2(6.0, 0.0), vec2(0.0, 6.0), vec2(-6.0, 0.0)].map(|d| at + d).to_vec();
        p.add(egui::Shape::closed_line(diamond, Stroke::new(2.0, pal().accent)));
    }
}

impl BimApp {
    /// The Door or Window tool's opening where `aim` has the pointer; none while another tool is on. Off every wall the last one
    /// in this view stays while the pointer is by it, so a click just off it still places it.
    pub(super) fn opening_hover(&mut self, aim: &Aim) {
        let door = match self.tool {
            Tool::Door => true,
            Tool::Window => false,
            _ => {
                (self.orbit.opening, self.orbit.opening_end_on) = (None, false);
                return;
            }
        };
        if self.orbit.opening.as_ref().is_some_and(|o| o.view != aim.view) {
            self.orbit.opening = None;
        }
        self.orbit.opening_end_on = false;
        let Some((on, w)) = aim.on.and_then(|on| Some((on, aim.model.wall(on.id)?))) else {
            let reach = SNAP * if aim.sight.is_cut() { 1.0 } else { f64::from(self.orbit.ppp) };
            if !self.orbit.opening.as_ref().zip(aim.at).is_some_and(|(o, at)| o.is_by(&aim.sight, at, reach)) {
                self.orbit.opening = None;
            }
            return;
        };
        // Cut across or seen end on, a wall shows a section no face to place one on.
        if aim.sight.is_cut() && on.face(aim.model, &aim.sight).is_none() {
            (self.orbit.opening, self.orbit.opening_end_on) = (None, true);
            return;
        }
        if !door && let Some(view) = aim.view {
            self.keep_opening_heights(aim, view);
        }
        self.orbit.opening = Some(self.opening_aim(aim, on, w, door));
    }

    /// The heights a window placed in `view` can take, found again only when the model or the view is another.
    fn keep_opening_heights(&mut self, aim: &Aim, view: Id) {
        let kept = self.orbit.opening_heights.as_ref();
        if kept.is_some_and(|k| k.view == view && std::ptr::eq(k.model.as_ptr(), aim.model)) {
            return;
        }
        // Kept by the project's own model, which is what a section shows: a weak hold keeps its address from being another's.
        let model = &self.session.model;
        self.orbit.opening_heights = std::ptr::eq(Arc::as_ptr(model), aim.model).then(|| Heights {
            model: Arc::downgrade(model),
            view,
            found: opening_heights::heights(model, aim.shown),
        });
    }

    /// What `door` or `window` would be given for wall `w` under the pointer: the wall, where along it (the middle of its stretch
    /// of wall when near it), how high in a section or an elevation, and which way it opens or faces; with the box it would fill.
    fn opening_aim(&self, aim: &Aim, on: On, w: &bimcraft_core::model::Wall, door: bool) -> OpeningAim {
        let (base, host, hit) = (aim.model, on.id, on.at);
        let cat = if door { "door" } else { "window" };
        let mut params = self.typed(cat, json!({"wall": host, "at": [hit[0].round(), hit[1].round()]}));
        let Ok(Element::Door(mut o) | Element::Window(mut o)) = bimcraft_core::opening_of(base, &params, door) else {
            return OpeningAim { params, ghost: None, at: hit, view: aim.view, stand: None };
        };
        // How many px a mm is there, along a step of 100 mm.
        let ppp = if aim.sight.is_cut() { 1.0 } else { f64::from(self.orbit.ppp) };
        let px_per_mm = |step: P3| {
            let (a, b) = (aim.sight.project(hit), aim.sight.project([0, 1, 2].map(|k| hit[k] + step[k])));
            ((b.0 - a.0).hypot(b.1 - a.1) / 100.0).max(1e-6)
        };
        // The middle of its stretch of wall, within SNAP px of it.
        let u = (w.end - w.start).unit();
        let offset = base.centred(&o, SNAP * ppp / px_per_mm([u.0 * 100.0, u.1 * 100.0, 0.0])).unwrap_or(o.offset).round();
        params["offset"] = json!(offset);
        params.as_object_mut().map(|p| p.remove("at"));
        o.offset = offset;
        let stand = aim.view.and_then(|view| {
            let kept = self.orbit.opening_heights.as_ref().filter(|k| k.view == view && std::ptr::eq(k.model.as_ptr(), base));
            let near = SNAP / px_per_mm([0.0, 0.0, 100.0]);
            let reach = if self.snaps_now().round { (near, opening_heights::step(base, near)) } else { (0.0, 0.0) };
            let none = opening_heights::Heights::default();
            opening_heights::stand(base, (door, host, &o), hit[2], kept.map_or(&none, |k| &k.found), (&aim.sight, aim.shown), reach)
        });
        if let Some(s) = &stand {
            params["level"] = json!(base.elements.id(s.level));
            params["sill"] = json!(s.sill);
            o.sill = s.z - base.own_base(w);
        }
        // The side of the wall the cursor is on: a door swings into it, a window faces out of it.
        let side = Axis::of(w).project(P2(hit[0], hit[1])).1 < walls::centre(base, w);
        let family = o.family.as_deref();
        let flips = if door { base.door_flips(family, &o.type_name) } else { base.window_flips(family) };
        self.place_flipped(&mut params, door, side, flips);
        let placed = o;
        let e = if door { Element::Door(placed.clone()) } else { Element::Window(placed.clone()) };
        let ghost = base.opening_type(&e).zip(base.opening_placement(&placed)).map(|(size, at)| {
            let (o3, along, across) = (at.origin, at.axes[0], at.axes[1]);
            let (half, deep) = (size.width / 2.0, base.thickness(w).max(10.0) / 2.0 + 5.0);
            let corner = |s: f64, d: f64, up: f64| [0, 1, 2].map(|k| o3[k] + along[k] * s + across[k] * d + if k == 2 { up } else { 0.0 });
            [
                corner(-half, -deep, 0.0),
                corner(half, -deep, 0.0),
                corner(half, -deep, size.height),
                corner(-half, -deep, size.height),
                corner(-half, deep, 0.0),
                corner(half, deep, 0.0),
                corner(half, deep, size.height),
                corner(-half, deep, size.height),
            ]
        });
        OpeningAim { params, ghost, at: hit, view: aim.view, stand }
    }

    /// The shadow of the opening a click would place, over the picture; in a section or an elevation with its sill and its head,
    /// and a line to the neighbour it is level with.
    pub(super) fn paint_opening(&self, p: &egui::Painter, screen: &dyn Fn(P3) -> Pos2) {
        let Some((aim, ghost)) = self.orbit.opening.as_ref().and_then(|a| Some((a, a.ghost.as_ref()?))) else { return };
        paint_ghost(p, ghost, screen);
        let Some(stand) = &aim.stand else { return };
        let m = &self.session.model;
        let on: Vec<Pos2> = ghost.iter().map(|q| screen(*q)).collect();
        let whole = Rect::from_points(&on);
        if !whole.is_finite() {
            return;
        }
        let ink = crate::style::canvas_pal().accent;
        if let Some(h) = &stand.with {
            let to = screen(h.at);
            let from = if to.x < whole.center().x { whole.left() } else { whole.right() };
            p.extend(egui::Shape::dashed_line(&[egui::pos2(from, to.y), to], Stroke::new(1.5, ink), 6.0, 4.0));
            p.circle_filled(to, 3.0, ink);
        }
        let head = stand.sill + ghost[2][2] - ghost[1][2];
        crate::canvas::tag(p, whole.center_top() - vec2(0.0, 4.0), egui::Align2::CENTER_BOTTOM, tf("Head Height {}", &[&m.length(head)]));
        // A door's is its floor.
        if self.tool == Tool::Door {
            return;
        }
        crate::canvas::tag(
            p,
            whole.center_bottom() + vec2(0.0, 4.0),
            egui::Align2::CENTER_TOP,
            tf("Sill Height {}", &[&m.length(stand.sill)]),
        );
    }

    /// A click of Door or Window in section or elevation `view` or in the 3D view: the opening aimed at under the cursor, placed.
    /// Says why where it can't be.
    pub(super) fn place_opening_aimed(&mut self, view: Option<Id>) {
        let door = self.tool == Tool::Door;
        let cat = if door { "door" } else { "window" };
        let Some(aim) = self.orbit.opening.take().filter(|a| a.view == view) else {
            let text = if self.orbit.opening_end_on {
                t("This wall doesn't face this view: place it in an elevation or a section the wall faces, in a plan or in a 3D view.")
            } else {
                t("Click a wall to place it.")
            };
            self.status = Status { text: text.into(), error: true, folders: Vec::new() };
            return;
        };
        self.snap_once = None;
        // A curtain wall's panel takes a wall of its own, and the opening stands in it, as Revit does.
        if let Some(host) = aim.params.get("wall").and_then(Value::as_u64)
            && self.session.model.wall(host).is_some_and(|w| bimcraft_core::curtain::pattern(&self.session.model, w).is_some())
        {
            let up = aim.at[2] - self.session.model.wall(host).map_or(0.0, |w| self.session.model.own_base(w));
            if self.place_opening_in_panel(host, P2(aim.at[0], aim.at[1]), up, door) {
                self.forget_flips();
            }
            return;
        }
        // The placement takes the pending hand and face; the next one starts as placed.
        if self.run(cat, aim.params).is_some() {
            self.forget_flips();
        }
    }

    /// The shadow of the opening a click would place: its box's corners.
    #[cfg(test)]
    pub(crate) fn opening_ghost(&self) -> Option<[P3; 8]> {
        self.orbit.opening.as_ref().and_then(|a| a.ghost)
    }

    /// How it would stand, where a section or an elevation sets its height.
    #[cfg(test)]
    pub(crate) fn opening_stand(&self) -> Option<Stand> {
        self.orbit.opening.as_ref().and_then(|a| a.stand)
    }

    /// Forgets the opening aimed at last, as if the cursor had never been on a wall.
    #[cfg(test)]
    pub(crate) fn orbit_forget_opening(&mut self) {
        self.orbit.opening = None;
    }
}
