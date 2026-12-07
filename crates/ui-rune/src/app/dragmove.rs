//! A drag from an element, with nothing in hand, moves the selection, as in egui's plan: the press that lands on an element takes it into the
//! selection when it is not in it, the drag shows where the selection would go (a lone door or window slides to the middle of its stretch
//! of wall), the release runs one `move`, and Escape gives the drag up with the selection as it was. A press that never goes past a click
//! is a click, and a drag from empty floor is a box (`app.rs`'s `sweep`). A child of `app` so it reaches the private handlers.

use bimcraft_core::geom::P2;
use bimcraft_core::ids::Id;

use super::{App, CLICK};
use crate::dragmove;

/// The press that may become the drag of the selection: the element it landed on, the model point it began at, where the drag has got to
/// (none until the pointer has gone past a click), the selection the drag's start replaced, and whether Escape gave it up.
#[derive(Clone, Debug, PartialEq)]
pub struct Moving {
    pub id: Id,
    pub from: P2,
    pub to: Option<P2>,
    pub prior: Option<Vec<Id>>,
    pub dead: bool,
}

impl App {
    /// The model point at a point of the canvas, if it has one.
    fn model_point(&self, at: (f32, f32)) -> Option<P2> {
        let p = self.camera.view(self.size.0, self.size.1).mm(at);
        (at.0.is_finite() && at.1.is_finite() && p.0.is_finite() && p.1.is_finite()).then_some(p)
    }

    /// A primary press at `at` over the plan, with nothing in hand and no grip taken: it may be the drag of what it landed on.
    pub fn drag_move_press(&mut self, at: (f32, f32)) {
        self.moving = None;
        let busy = self.tool.is_some() || self.region || self.pasting.is_some() || self.gripping() || self.boundary.is_some();
        if busy || !(at.0.is_finite() && at.1.is_finite()) {
            return;
        }
        let (Some(id), Some(from)) = (self.pick(at.0, at.1), self.model_point(at)) else { return };
        self.moving = Some(Moving { id, from, to: None, prior: None, dead: false });
    }

    /// The pointer is at `to` with the press that began at `from` held. True when the press is the selection's drag (so it is no box); the
    /// first time it goes past a click, the element it landed on is taken into the selection if it was not in it.
    pub fn drag_move_sweep(&mut self, from: (f32, f32), to: (f32, f32)) -> bool {
        let Some(mut m) = self.moving.take() else { return false };
        // A tool picked while the button is held takes over the press, and the selection the drag replaced comes back.
        if self.tool.is_some() || self.region {
            if let Some(prior) = m.prior.take() {
                self.selection = prior;
                self.refresh();
            }
            return false;
        }
        if !m.dead && (to.0 - from.0).hypot(to.1 - from.1) > CLICK && !self.region {
            if m.to.is_none() && !self.selection.contains(&m.id) {
                m.prior = Some(std::mem::replace(&mut self.selection, vec![m.id]));
                self.refresh();
            }
            m.to = self.model_point(to).or(m.to);
        }
        self.moving = Some(m);
        true
    }

    /// How far the drag now going would move the selection, mm: what the plan draws the selection's ghost by.
    pub fn drag_move_by(&self) -> Option<P2> {
        let m = self.moving.as_ref().filter(|m| !m.dead)?;
        let to = m.to?;
        Some(dragmove::by(&self.session.model, &self.selection, m.from, to, self.camera.scale))
    }

    /// The press ended at `to`, having begun at `from`. True when it was the selection's drag and is over (the `move` ran, or the drag
    /// was given up); false when it was only a click, which the caller takes as one (a drag that came back to where it began is one too,
    /// with the selection it replaced put back for the click to pick from).
    pub fn drag_move_release(&mut self, from: (f32, f32), to: (f32, f32)) -> bool {
        let Some(m) = self.moving.take() else { return false };
        if m.dead {
            return true;
        }
        if self.tool.is_some() || self.region {
            return false;
        }
        let Some(first) = m.to else { return false };
        let at = self.model_point(to).unwrap_or(first);
        if (to.0 - from.0).hypot(to.1 - from.1) <= CLICK {
            if let Some(prior) = m.prior {
                self.selection = prior;
                self.refresh();
            }
            return false;
        }
        let by = dragmove::by(&self.session.model, &self.selection, m.from, at, self.camera.scale);
        if let Some(params) = dragmove::params(&self.session.model, &self.selection, by) {
            self.run("move", &params);
        }
        true
    }

    /// Escape, or a press that is cancelled: the drag is given up with the selection as it was, and what is left of the press does nothing.
    /// Whether a drag was under way.
    pub fn drag_move_cancel(&mut self) -> bool {
        let Some(m) = self.moving.as_mut() else { return false };
        let began = m.to.is_some() && !m.dead;
        m.dead = true;
        m.to = None;
        if let Some(prior) = m.prior.take() {
            self.selection = prior;
            self.refresh();
        }
        began
    }
}

#[cfg(test)]
#[path = "dragmove_tests.rs"]
mod tests;
