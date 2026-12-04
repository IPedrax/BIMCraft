//! The handles of the wall or column selected alone in a 3D view (`bimcraft_core::handles`, egui's `orbit.rs`): a wall's two ends and an
//! arrow-less square on its top and its base, a column's place and its top and base. A press on one takes it; a drag moves it, over the plane
//! of its height for the ends and the place, up or down its plumb line (landing on a level within reach) for a top or a base, and the
//! element is drawn as it would stand; let go, the core's command for that move runs (`handles::command`: `move` or `modify`, one undo
//! step). Not here: the snaps a plan lends the ends (the pointer's own place, to 10 mm), the level and window handles, and the work plane's
//! surface under a handle. A child of `app` so it reaches the private handlers.

use bimcraft_core::geom::P2;
use bimcraft_core::handles::{self, Handle};
use bimcraft_core::view3d::P3;

use super::App;
use crate::orbit::HandleHold;
use crate::views::ViewKind;

/// How near a handle, points, a press takes it.
const GRIP: f32 = 10.0;

/// A millimetre length rounded to 10 mm, as the plan puts a point.
fn tens(v: f64) -> f64 {
    (v / 10.0).round() * 10.0
}

impl App {
    /// The handles of the element selected alone, where each stands; none while it is not alone or has none.
    pub fn orbit_handles(&self) -> Vec<(Handle, P3)> {
        match (self.view, self.selection.as_slice()) {
            (ViewKind::View3D(_), [id]) => handles::of(&self.session.model, *id),
            _ => Vec::new(),
        }
    }

    /// The handle within reach of `at` (a point of the canvas), nearest first.
    pub fn orbit_handle_at(&self, at: (f32, f32)) -> Option<(Handle, P3)> {
        let cam = self.orbit.camera?;
        if !(at.0.is_finite() && at.1.is_finite()) {
            return None;
        }
        self.orbit_handles()
            .into_iter()
            .filter_map(|(h, p)| {
                let (x, y, _) = cam.project(p);
                let d = (x as f32 - at.0).hypot(y as f32 - at.1);
                (d.is_finite() && d <= GRIP).then_some((d, (h, p)))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, hp)| hp)
    }

    /// A press at `at` takes the handle under it, if there is one. Whether it did.
    pub fn orbit_handle_press(&mut self, at: (f32, f32)) -> bool {
        let (Some((handle, grip)), [id]) = (self.orbit_handle_at(at), self.selection.as_slice()) else { return false };
        self.orbit.handle_held = Some(HandleHold { id: *id, handle, grip, from: at });
        true
    }

    /// The pointer is at `to` with a handle held: where the handle would go. Whether one is held.
    pub fn orbit_handle_drag(&mut self, to: (f32, f32)) -> bool {
        let (Some(held), Some(cam)) = (self.orbit.handle_held, self.orbit.camera) else { return false };
        if !(to.0.is_finite() && to.1.is_finite()) {
            return true;
        }
        let (a, b) = ((f64::from(held.from.0), f64::from(held.from.1)), (f64::from(to.0), f64::from(to.1)));
        let at = if held.handle.vertical() {
            // Up or down its plumb line, landing on a level within a few pixels.
            cam.along(2, held.grip, a, b).map(|by| {
                let reach = f64::from(GRIP) / cam.scale.max(1e-9);
                (P2(held.grip[0], held.grip[1]), handles::settled(&self.session.model, (held.grip[2] + by).round(), reach))
            })
        } else {
            cam.on_plane(b, held.grip[2]).map(|q| (P2(tens(q[0]), tens(q[1])), held.grip[2]))
        };
        self.orbit.handle_now = at.filter(|(p, z)| p.0.is_finite() && p.1.is_finite() && z.is_finite());
        true
    }

    /// The handle is let go at `to`: the core's command for the move runs. Whether a handle was held.
    pub fn orbit_handle_release(&mut self, to: (f32, f32)) -> bool {
        if self.orbit.handle_held.is_none() {
            return false;
        }
        self.orbit_handle_drag(to);
        let (held, now) = (self.orbit.handle_held.take(), self.orbit.handle_now.take());
        if let (Some(held), Some((at, z))) = (held, now)
            && let Some((name, params)) = handles::command(&self.session.model, held.id, held.handle, at, z)
        {
            self.run(name, &params);
        }
        true
    }

    /// Esc, or a press that is cancelled: the handle is let go and the element stays as it was.
    pub fn orbit_handle_cancel(&mut self) -> bool {
        let held = self.orbit.handle_held.take().is_some();
        self.orbit.handle_now = None;
        held
    }

    /// The element as it would stand with the handle held where it is dragged to, as closed outlines in space.
    pub fn orbit_handle_preview(&self) -> Vec<Vec<P3>> {
        match (self.orbit.handle_held, self.orbit.handle_now) {
            (Some(held), Some((at, z))) => handles::preview(&self.session.model, held.id, held.handle, at, z),
            _ => Vec::new(),
        }
    }

    /// A press that begins at `at` takes a grip of the view: the section box's, else a handle's. Whether it took one.
    pub fn orbit_grip_press(&mut self, at: (f32, f32)) -> bool {
        self.orbit_box_press(at) || self.orbit_handle_press(at)
    }

    /// The pointer is at `to` with a grip held: the box's face or the handle follows it. Whether a grip is held.
    pub fn orbit_grip_drag(&mut self, to: (f32, f32)) -> bool {
        self.orbit_box_drag(to) || self.orbit_handle_drag(to)
    }

    /// The grip is let go at `to`: the move is made. Whether a grip was held.
    pub fn orbit_grip_release(&mut self, to: (f32, f32)) -> bool {
        self.orbit_box_release(to) || self.orbit_handle_release(to)
    }

    /// Esc: whatever grip is held is let go, nothing changed. Whether one was.
    pub fn orbit_grip_cancel(&mut self) -> bool {
        let (a, b) = (self.orbit_box_cancel(), self.orbit_handle_cancel());
        a || b
    }
}

#[cfg(test)]
#[path = "orbit_handles_tests.rs"]
mod tests;
