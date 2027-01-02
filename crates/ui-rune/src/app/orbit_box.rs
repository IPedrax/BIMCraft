//! The 3D view's section box (`section_box` command, egui's `section_box.rs`): turned on and off from the top bar and by BX, drawn as a frame
//! round what it keeps with a grip in the middle of each face, and a drag of a grip moves that face along its axis (`move_box_face`, the
//! drag's part along the axis as the picture shows it, `Camera::along`). The frame follows the pointer while the grip is held, the picture
//! is cut to the box as the drag has it (the request carries it, `orbit::Request::section`; the project's box is untouched), and the
//! box is set when the grip is let go, as one `section_box` command. A view that hides its section box
//! (`graphics`) draws neither frame nor grips, and stays cut. Not here: selecting the box by its frame to hide it, Linked 3D View, and the
//! faces typed in Properties (the command's form takes them).
//! A child of `app` so it reaches the private handlers.

use bimcraft_core::graphics::section_box_frame;
use bimcraft_core::ids::Id;
use bimcraft_core::model::{Element, SectionBox};
use bimcraft_core::view3d::{P3, box_grips, move_box_face};
use serde_json::json;

use super::App;
use crate::lang::t;
use crate::orbit::BoxHold;
use crate::views::ViewKind;

/// How near a grip, points, a press takes it.
const GRIP: f32 = 8.0;

impl App {
    /// The id of the 3D view shown, if it has one (the default `{3D}` has none until something changes it).
    fn orbit_view_id(&self) -> Option<Id> {
        match self.view {
            ViewKind::View3D(view) => view.or_else(|| self.session.model.default_3d()),
            _ => None,
        }
    }

    /// The section box of the 3D view shown, as the project holds it, on or off.
    pub fn orbit_section_box(&self) -> Option<SectionBox> {
        match self.orbit_view_id().and_then(|id| self.session.model.elements.get(id)) {
            Some(Element::View3D(v)) => v.section_box,
            _ => None,
        }
    }

    /// Whether the view hides the frame of its section box (`section_box_frame`), with what it hides or reveals for now: its grips
    /// then take nothing either, and the cut stays.
    pub fn orbit_box_hidden(&self) -> bool {
        let model = self.tempview.drawn(&self.session.model, self.view);
        self.orbit_view_id().is_some_and(|id| section_box_frame(model, id).is_none())
    }

    /// The box the view shows, unless it hides its frame: while a grip is dragged the box as the drag has it, else the project's while it is on.
    pub fn orbit_box_extent(&self) -> Option<(P3, P3)> {
        if self.orbit_box_hidden() {
            return None;
        }
        self.orbit.box_now.or_else(|| self.orbit_section_box().filter(|b| b.on).map(|b| (b.min, b.max)))
    }

    /// BX and the top bar's button: the box turned off if it is on, else on (fitted round the model the first time).
    pub fn orbit_toggle_box(&mut self) -> bool {
        let ViewKind::View3D(view) = self.view else {
            self.message = Some(t("The section box is a 3D view's: open one first.").to_string());
            return false;
        };
        let on = self.orbit_section_box().is_some_and(|b| b.on);
        self.run("section_box", &json!({"view": view.map_or(json!("{3D}"), |id| json!(id)), "on": !on}))
    }

    /// The grip of the box within reach of `at` (a point of the canvas), as `box_grips` orders them: west, east, south, north, bottom, top.
    pub fn orbit_box_grip(&self, at: (f32, f32)) -> Option<usize> {
        let (cam, b) = (self.orbit.camera?, self.orbit_box_extent()?);
        if !(at.0.is_finite() && at.1.is_finite()) {
            return None;
        }
        box_grips(b).iter().position(|g| {
            let (x, y, _) = cam.project(*g);
            x.is_finite() && y.is_finite() && (x as f32 - at.0).hypot(y as f32 - at.1) <= GRIP
        })
    }

    /// A press at `at` takes the grip under it, if there is one. Whether it did: the press is then the grip's, not a pick's or a box's.
    pub fn orbit_box_press(&mut self, at: (f32, f32)) -> bool {
        let (Some(face), Some(start)) = (self.orbit_box_grip(at), self.orbit_box_extent()) else { return false };
        self.orbit.box_held = Some(BoxHold { face, from: at, start, grip: box_grips(start)[face] });
        true
    }

    /// The pointer is at `to` with a grip held: the face follows it along its axis, as far as the box allows. Whether a grip is held.
    pub fn orbit_box_drag(&mut self, to: (f32, f32)) -> bool {
        let (Some(held), Some(cam)) = (self.orbit.box_held, self.orbit.camera) else { return false };
        if to.0.is_finite() && to.1.is_finite() {
            let (a, b) = ((f64::from(held.from.0), f64::from(held.from.1)), (f64::from(to.0), f64::from(to.1)));
            let by = cam.along(held.face / 2, held.grip, a, b).unwrap_or(0.0);
            self.orbit.box_now = Some(move_box_face(held.start, held.face, by));
            // The picture is cut to the box as the drag has it: the thread answers the newest, so a fast drag is not queued.
            self.ask_orbit();
        }
        true
    }

    /// The grip is let go at `to`: the box as it is dragged to is set through the engine. Whether a grip was held.
    pub fn orbit_box_release(&mut self, to: (f32, f32)) -> bool {
        if self.orbit.box_held.is_none() {
            return false;
        }
        self.orbit_box_drag(to);
        let (held, now) = (self.orbit.box_held.take(), self.orbit.box_now.take());
        // A press that hardly moved sets nothing: the box is not rounded to 10 mm by a click.
        if let (Some(held), Some((lo, hi))) = (held, now)
            && (to.0 - held.from.0).hypot(to.1 - held.from.1) > super::CLICK
            && (lo, hi) != held.start
            && let ViewKind::View3D(view) = self.view
        {
            self.run("section_box", &json!({"view": view.map_or(json!("{3D}"), |id| json!(id)), "min": lo, "max": hi}));
        }
        // The picture is the project's again: the box it was set to, or the one it had.
        self.ask_orbit();
        true
    }

    /// Esc, or a press that is cancelled: the grip is let go and the box stays as it was.
    pub fn orbit_box_cancel(&mut self) -> bool {
        let held = self.orbit.box_held.take().is_some();
        self.orbit.box_now = None;
        self.ask_orbit();
        held
    }
}

#[cfg(test)]
#[path = "orbit_box_tests.rs"]
mod tests;
