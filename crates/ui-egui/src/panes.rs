//! What each view on screen keeps between frames, while several stand side by side (Tile, Split, a floating view): its
//! drawing, its picture, their triangles on the card, and who makes the next. The active view's is in the window's own fields
//! ([`BimApp::cut`] and the others), which the tools read; every other view's waits in [`BimApp::panes`] and stands there only
//! while the view is drawn. One for them all, each view threw away what the one before it had made, at every frame, and two
//! sections cancelled each other's pictures for ever.

use std::mem::swap;

use crate::canvas::PlanCache;
use crate::dock::Arrange;
use crate::{BimApp, Sheet, drafting, paper, section, underlay};

/// What a view that isn't the active one keeps.
pub(crate) struct Pane {
    pub(crate) plan: PlanCache,
    pub(crate) cut: section::Cut,
    pub(crate) drafted: drafting::Drawn,
    pub(crate) paper: paper::Papers,
    underlay: underlay::Layer,
}

impl Pane {
    /// Whether a worker is making its drawing or its picture.
    pub(crate) fn busy(&self) -> bool {
        self.plan.busy() || self.cut.busy()
    }
}

impl BimApp {
    /// A view's that has nothing made yet.
    fn new_pane(&self) -> Pane {
        Pane {
            plan: PlanCache::default(),
            cut: self.cut.fresh(),
            drafted: Default::default(),
            paper: Default::default(),
            underlay: Default::default(),
        }
    }

    /// Puts `pane` in the window's fields, and what they held in `pane`.
    fn swap_pane(&mut self, pane: &mut Pane) {
        swap(&mut self.canvas.drawing, &mut pane.plan);
        swap(&mut self.cut, &mut pane.cut);
        swap(&mut self.drafted, &mut pane.drafted);
        swap(&mut self.paper, &mut pane.paper);
        swap(&mut self.underlay, &mut pane.underlay);
    }

    /// Draws `sheet`, which isn't the active view, with what it keeps of its own.
    pub(crate) fn in_pane(&mut self, sheet: Sheet, draw: impl FnOnce(&mut Self)) {
        let mut pane = self.panes.remove(&sheet).unwrap_or_else(|| self.new_pane());
        self.swap_pane(&mut pane);
        draw(self);
        self.swap_pane(&mut pane);
        self.panes.insert(sheet, pane);
    }

    /// `to` is about to be the active view: what it keeps goes with it, and the view it takes over from keeps its own where it
    /// stays on screen, so neither is drawn again for it.
    pub(crate) fn hand_pane_over(&mut self, to: Sheet) {
        let from = self.sheet;
        if from == to {
            return;
        }
        // The tabs' pane shows the view opened, unless that floats.
        let stays = !matches!(from, Sheet::Family(..))
            && self.shows_beside(from)
            && (self.arrange == Arrange::Tile || self.floats(from) || self.floats(to));
        let kept = self.panes.remove(&to);
        if stays {
            // A drag on its sheet ends with it.
            self.paper.let_go();
            let mut pane = kept.unwrap_or_else(|| self.new_pane());
            self.swap_pane(&mut pane);
            self.panes.insert(from, pane);
        } else if let Some(mut pane) = kept {
            self.swap_pane(&mut pane);
        }
    }

    /// Whether `sheet` shows now: in a window or a cell of its own, or in the pane the tabs show.
    fn shows_beside(&self, sheet: Sheet) -> bool {
        self.floats(sheet) || if self.arrange == Arrange::Tile { self.views.contains(&sheet) } else { self.front == sheet }
    }

    /// Lets go of what views no longer on screen kept.
    pub(crate) fn prune_panes(&mut self) {
        let mut panes = std::mem::take(&mut self.panes);
        let active = self.tab_sheet();
        panes.retain(|sheet, _| *sheet != active && self.shows_beside(*sheet));
        self.panes = panes;
    }
}
