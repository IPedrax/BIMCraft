//! The sheet shown: what its canvas's handlers do to `App`, which asks the sheet's thread (`paper::Paper`) for the picture and takes it
//! in. As in a section, the selection and the hovered element are the model's: a click on a view of the sheet selects its viewport.

use bimcraft_core::model::Element;
use serde_json::json;

use super::{App, CLICK};
use crate::select::{self, How, Rubber};
use crate::views::ViewKind;

impl App {
    /// The sheet canvas has laid out at `w` x `h` points.
    pub fn paper_resize(&mut self, w: f32, h: f32) {
        if self.paper.resize(w, h) {
            self.ask_paper();
        }
    }

    /// Asks for the picture of the sheet shown, for its camera and the model; another kind of view lets the thread and the picture go.
    pub(super) fn ask_paper(&mut self) {
        match self.view {
            ViewKind::Sheet(id) => {
                self.paper.show(id, self.size);
                self.paper.ask(&self.session.model);
            }
            _ => self.paper.stop(),
        }
    }

    /// The pointer is at `x`, `y` over the sheet: what is under it is hovered.
    pub fn paper_hover(&mut self, x: f32, y: f32) {
        let at = (x.is_finite() && y.is_finite()).then_some((x, y));
        self.paper.cursor = at;
        self.hovered = at.and_then(|(x, y)| self.paper.pick(x, y));
    }

    pub fn paper_leave(&mut self) {
        self.paper.cursor = None;
        self.hovered = None;
    }

    /// The wheel: closer (`factor` above 1) about the pointer.
    pub fn paper_zoom(&mut self, x: f32, y: f32, factor: f32) {
        self.paper.zoom((x, y), f64::from(factor));
        self.ask_paper();
    }

    /// The zoom buttons: closer or farther about the middle of the canvas.
    pub fn paper_zoom_by(&mut self, factor: f64) {
        let (w, h) = self.paper.size;
        self.paper.zoom((w / 2.0, h / 2.0), factor);
        self.ask_paper();
    }

    /// Zoom to Fit: the whole paper framed again.
    pub fn paper_fit(&mut self) {
        self.paper.fit();
        self.ask_paper();
    }

    pub fn paper_grab(&mut self) {
        self.paper.followed = (0.0, 0.0);
    }

    /// The primary button is pressed at `at` with no tool in hand: on a view or a note of the sheet it takes that, selected, to carry; the
    /// press is then the carry's and picks and boxes nothing unless it comes to no more than a click.
    pub fn paper_carry_press(&mut self, at: (f32, f32)) -> bool {
        if self.tool.is_some() || self.region || !(at.0.is_finite() && at.1.is_finite()) {
            return false;
        }
        let Some(found) = self
            .paper
            .pick(at.0, at.1)
            .filter(|id| matches!(self.session.model.elements.get(*id), Some(Element::Viewport(_) | Element::Text(_))))
        else {
            return false;
        };
        if !self.selection.contains(&found) {
            self.select(vec![found]);
        }
        self.paper.carry = Some((at, at));
        true
    }

    /// The pointer is at `to` with a view or a note carried: its frame follows. Whether one is carried.
    pub fn paper_carry_drag(&mut self, to: (f32, f32)) -> bool {
        let Some((from, _)) = self.paper.carry else { return false };
        if to.0.is_finite() && to.1.is_finite() {
            self.paper.carry = Some((from, to));
        }
        true
    }

    /// The press ends at `to`: what was carried moves by the paper between the two points, in millimetres, as one `move` (a press that
    /// travelled no more than a click moves nothing and is left to pick). Whether a carry was made that was more than a click.
    pub fn paper_carry_release(&mut self, to: (f32, f32)) -> bool {
        let Some((from, _)) = self.paper.carry.take() else { return false };
        if !(to.0.is_finite() && to.1.is_finite()) || (to.0 - from.0).hypot(to.1 - from.1) <= CLICK {
            return false;
        }
        let view = self.paper.camera.view(self.paper.size.0, self.paper.size.1);
        let (a, b) = (view.mm(from), view.mm(to));
        let by = ((b.0 - a.0).round(), (b.1 - a.1).round());
        if by.0.is_finite() && by.1.is_finite() && (by.0 != 0.0 || by.1 != 0.0) && !self.selection.is_empty() {
            self.run("move", &json!({"ids": self.selection, "by": [by.0, by.1]}));
        }
        true
    }

    /// Esc, or a press that is cancelled: what was carried stays where it was.
    pub fn paper_carry_cancel(&mut self) -> bool {
        self.paper.carry.take().is_some()
    }

    /// The pointer has travelled `dx`, `dy` points since the press: the sheet follows it.
    pub fn paper_pan(&mut self, dx: f32, dy: f32) {
        self.paper.pan(dx, dy);
        self.ask_paper();
    }

    /// The primary button is dragging, from `from` to `to`: it drags out a box (a window whichever way, with Zoom In Region armed).
    pub fn paper_sweep(&mut self, from: (f32, f32), to: (f32, f32)) {
        if self.paper_carry_drag(to) {
            return;
        }
        if ![from.0, from.1, to.0, to.1].iter().all(|v| v.is_finite()) || (to.0 - from.0).hypot(to.1 - from.1) <= CLICK {
            return;
        }
        self.rubber = Some(if self.region {
            Rubber { from: (from.0.min(to.0), from.1.min(to.1)), to: (from.0.max(to.0), from.1.max(to.1)) }
        } else {
            Rubber { from, to }
        });
    }

    /// The press that began at `from` ended at `to`: a click if it hardly moved, which picks; else the box it dragged out takes what
    /// it holds, or what it touches when it went right to left (or zooms to it, with Zoom In Region armed).
    pub fn paper_release(&mut self, from: (f32, f32), to: (f32, f32), how: How) {
        // A view or a note that was carried is put down: moved, unless the press came to no more than a click.
        if self.paper_carry_release(to) {
            self.rubber = None;
            return;
        }
        let band = self.rubber.take();
        if ![from.0, from.1, to.0, to.1].iter().all(|v| v.is_finite()) {
            return;
        }
        if self.region {
            if band.is_some() && self.paper.zoom_region(from, to) {
                self.region = false;
                self.ask_paper();
            }
        } else if (to.0 - from.0).hypot(to.1 - from.1) <= CLICK {
            let found = self.paper.pick(to.0, to.1);
            select::apply(&mut self.selection, found.into_iter().collect(), how);
            self.refresh();
        } else if band.is_some() {
            let r = Rubber { from, to };
            let found = self.paper.in_box(r.from, r.to, r.crossing());
            select::apply(&mut self.selection, found, how);
            self.refresh();
        }
    }
}

#[cfg(test)]
mod tests;
