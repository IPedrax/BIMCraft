//! Measure in a family's plans and elevations (slice 6, egui's `editor/measure.rs`): a ruler laid by two clicks, snapped as the Modify
//! tools' points are, read in the status line and over the view (its length, its angle from the view's across, and its parts across and
//! up), changing nothing. The ruler stays on show until the next first click, Escape or another tool, as the project's Measure does.
//! It is not a step of the document's history.

use bimcraft_core::family::views::Which;
use bimcraft_core::geom::P2;
use bimcraft_core::snap::{Ruler, ruler};
use bimcraft_core::units::Units;

use crate::lang::tf;

/// The Measure tool: its first click once made, and the ruler last laid (its ends, the view's millimetres, and the view it was laid in).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Measuring {
    pub first: Option<P2>,
    pub laid: Option<(P2, P2, Which)>,
}

/// What a ruler reads, as the status line and the view say it: its length, its angle and its parts, in the project's units.
pub fn read(r: &Ruler, units: Units) -> String {
    tf(
        "Measure: {}, {}°, across {}, up {}",
        &[&units.with_unit(r.length), &format!("{:.2}", r.angle), &units.with_unit(r.dx), &units.with_unit(r.dy)],
    )
}

impl Measuring {
    /// What the ruler last laid reads; none before the second click, or once another first click begins one.
    pub fn measured(&self) -> Option<Ruler> {
        self.laid.map(|(a, b, _)| ruler(a, b))
    }

    /// A click at `q` (the view's millimetres, snapped) in view `which`: its first, or its second, which lays the ruler and says what it
    /// reads.
    pub fn click(&mut self, q: P2, which: Which, units: Units) -> Option<String> {
        match self.first {
            Some(a) if a.dist(q) > 1e-6 => {
                self.first = None;
                self.laid = Some((a, q, which));
                Some(read(&ruler(a, q), units))
            }
            Some(_) => None,
            None => {
                self.first = Some(q);
                self.laid = None;
                None
            }
        }
    }

    /// Escape: the first click let go. True when there was one; else the tool is put down by the caller.
    pub fn escape(&mut self) -> bool {
        self.first.take().is_some()
    }
}
