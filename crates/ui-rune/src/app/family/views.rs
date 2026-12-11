//! The family window's views in the app (slice 2): asking the thread for the view shown, and what the pointer, the wheel and the buttons
//! do to the view and to the selection. The picking is `family::select::Scene`'s, the zoom `family::views::Views`'s: this is the part that
//! reaches the document shown.

use std::sync::Arc;

use bimcraft_core::family::select::Picked;
use bimcraft_core::family::views::Which;

use crate::app::{App, CLICK};
use crate::family::select::{How, Pt};
use crate::select::Rubber;

fn finite(p: Pt) -> bool {
    p.0.is_finite() && p.1.is_finite()
}

impl App {
    /// Asks the thread for the view shown of the document shown, unless it is what it was asked last.
    pub(super) fn ask_family_view(&mut self) {
        let Some(doc) = self.families.active_doc_mut() else { return };
        // While {3D} is shown the plans and elevations are not made: the one shown next is, when it is shown.
        if doc.scene.on {
            return;
        }
        let (model, name, type_name) = (Arc::clone(doc.model()), doc.name(), doc.preview_type());
        doc.views.ask(&model, &name, &type_name, &doc.scene.display);
    }

    /// Shows view `which` of the document shown.
    pub fn family_show(&mut self, which: Which) {
        if let Some(doc) = self.families.active_doc_mut() {
            doc.scene.on = false;
            doc.scene.hover_at(None);
            doc.views.show(which);
        }
        self.ask_family_view();
    }

    /// The canvas has laid out at `w` x `h` points.
    pub fn family_resize(&mut self, w: f32, h: f32) {
        if self.families.active_doc_mut().is_some_and(|d| d.views.resize(w, h)) {
            self.ask_family_view();
        }
    }

    /// The wheel: closer or farther about the point under the pointer.
    pub fn family_zoom(&mut self, x: f32, y: f32, factor: f64) {
        if self.families.active_doc_mut().is_some_and(|d| d.views.zoom_about((x, y), factor)) {
            self.ask_family_view();
        }
    }

    /// The zoom buttons: closer or farther about the middle of the canvas.
    pub fn family_zoom_by(&mut self, factor: f64) {
        if let Some(doc) = self.families.active_doc_mut() {
            let (w, h) = doc.views.size;
            doc.views.zoom_about((w / 2.0, h / 2.0), factor);
        }
        self.ask_family_view();
    }

    /// Zoom to Fit: the view shown fitted afresh to what the family takes up now.
    pub fn family_fit(&mut self) {
        if let Some(doc) = self.families.active_doc_mut() {
            // In {3D} it is the camera that frames the family again (an adaptive family's modelling view has its own).
            if doc.modelling() {
                doc.adaptive.reframe();
            } else if doc.scene.on {
                doc.scene.orbit.fit()
            } else {
                doc.views.fit()
            }
        }
        self.ask_family_view();
        self.ask_family_scene();
    }

    /// Previous Pan/Zoom: back to the frame before the last zoom command. False with none to go back to.
    pub fn family_previous_zoom(&mut self) -> bool {
        let went = self.families.active_doc_mut().is_some_and(|d| !d.scene.on && d.views.previous());
        self.ask_family_view();
        went
    }

    /// A press on the view starts a drag.
    pub fn family_grab(&mut self) {
        if let Some(doc) = self.families.active_doc_mut() {
            doc.views.grab();
        }
    }

    /// The pointer dragging with the middle button, `dx`, `dy` points from where it was pressed: the view follows it.
    pub fn family_pan(&mut self, dx: f32, dy: f32) {
        if self.families.active_doc_mut().is_some_and(|d| d.views.pan_by(dx, dy)) {
            self.ask_family_view();
        }
    }

    /// The pointer over the canvas at `x`, `y`: what a click there would take lights.
    pub fn family_hover(&mut self, x: f32, y: f32) {
        let Some(doc) = self.families.active_doc_mut() else { return };
        let hit = if finite((x, y)) { doc.views.current().and_then(|m| m.scene().pick((x, y))) } else { None };
        doc.views.hover = hit;
    }

    /// The pointer left the canvas.
    pub fn family_leave(&mut self) {
        if let Some(doc) = self.families.active_doc_mut() {
            doc.views.hover = None;
        }
    }

    /// The primary button is dragging, from `from` to `to`: it drags out a box over the view, once it has travelled past a click.
    pub fn family_sweep(&mut self, from: Pt, to: Pt) {
        if !finite(from) || !finite(to) || (to.0 - from.0).hypot(to.1 - from.1) <= CLICK {
            return;
        }
        if let Some(doc) = self.families.active_doc_mut() {
            doc.views.rubber = Some(Rubber { from, to });
        }
    }

    /// The press that drags out a box was cancelled: the box goes.
    pub fn family_cancel(&mut self) {
        if let Some(doc) = self.families.active_doc_mut() {
            doc.views.rubber = None;
        }
    }

    /// A press that began at `from` ended at `to`: a click if it hardly moved, which picks (on nothing, a plain click lets the selection
    /// go); else the box it dragged out takes what it holds, or what it touches when it went right to left.
    pub fn family_release(&mut self, from: Pt, to: Pt, how: How) {
        let Some(doc) = self.families.active_doc_mut() else { return };
        let band = doc.views.rubber.take();
        if !finite(from) || !finite(to) {
            return;
        }
        let found: Option<Vec<Picked>> = if (to.0 - from.0).hypot(to.1 - from.1) <= CLICK {
            doc.views.current().map(|m| m.scene().pick(to).into_iter().collect())
        } else if band.is_some() {
            doc.views.current().map(|m| m.scene().in_box(from, to))
        } else {
            None
        };
        if let Some(found) = found {
            doc.selection.apply(&found, how);
        }
    }
}

#[cfg(test)]
mod tests;
