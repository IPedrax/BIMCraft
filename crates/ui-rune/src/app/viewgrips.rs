//! The grips of the section or elevation selected alone, in the plan: the press that takes one, the drag that shows the view as it would
//! stand, and the `move` it ends in (`viewgrips.rs`). They share the wall's grips' door in `app/grips.rs` (`grip_down`, `grip_move`,
//! `grip_up`), so the plan's handlers need not know them. A child of `app` so it reaches the private handlers (`run`).

use bimcraft_core::geom::P2;
use bimcraft_core::model::Section;

use super::App;
use crate::viewgrips::{self, Gripped, Held};

impl App {
    /// The section or elevation whose parts are grips: selected alone, with no tool in hand.
    pub fn view_gripped(&self) -> Option<Gripped> {
        viewgrips::gripped(&self.session.model, &self.selection, self.tool.is_some())
    }

    fn view_point(&self, x: f32, y: f32) -> Option<P2> {
        let p = self.camera.view(self.size.0, self.size.1).mm((x, y));
        (x.is_finite() && y.is_finite() && p.0.is_finite() && p.1.is_finite()).then_some(p)
    }

    /// A press at canvas point `x`, `y`: on a part of the view selected alone it takes that part, and the press is the drag of it. False
    /// when it is not on one, and the press goes on as it did.
    pub fn view_grip_down(&mut self, x: f32, y: f32) -> bool {
        let (Some(g), Some(p)) = (self.view_gripped(), self.view_point(x, y)) else { return false };
        let Some(part) = viewgrips::part_at(&g, p, self.camera.scale) else { return false };
        self.tooling.view_grip = Some(Held { id: g.id, part, from: p, to: p });
        true
    }

    /// The pointer is at canvas point `x`, `y` with a part held: the view follows it. A pointer that is no number leaves it where it was.
    pub fn view_grip_move(&mut self, x: f32, y: f32) {
        if let (Some(held), Some(to)) = (self.tooling.view_grip, self.view_point(x, y)) {
            self.tooling.view_grip = Some(Held { to, ..held });
        }
    }

    /// The press is let go: the part moves, unless the drag was cancelled or went nowhere.
    pub fn view_grip_up(&mut self, cancelled: bool) {
        let Some(held) = self.tooling.view_grip.take() else { return };
        if cancelled {
            return;
        }
        if let Some(params) = viewgrips::params(held) {
            self.run("move", &params);
        }
    }

    /// The extent of the view selected alone as the plan shows it: the view as it stands, or as the part held would leave it, and the part held.
    pub fn view_extent_shown(&self) -> Option<(Section, Option<bimcraft_core::elevation::Part>)> {
        let g = self.view_gripped()?;
        let held = self.tooling.view_grip.filter(|h| h.id == g.id);
        Some((viewgrips::shown(&g, held), held.map(|h| h.part)))
    }
}

#[cfg(test)]
#[path = "viewgrips_tests.rs"]
mod tests;
