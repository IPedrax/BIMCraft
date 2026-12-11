//! Slice 7, dimensions (egui's `editor/dimensions.rs`): Aligned Dimension (DI), Radial, Diameter and Angular Dimension, Align (AL), a
//! dimension's label (a family parameter), its locks and EQ, "Constraints are not satisfied" with Remove Constraints, and Create Parameter.
//!
//! What a dimension is, the solving and the marks are the core's (`family::constraints`); this is what the window needs on top of them and
//! needs no window: `geom` (where the padlocks, the EQ toggle and an angular arc stand on the canvas, and what a click on them is),
//! `pick` (the reference under the pointer, which may follow which, the dimension a click makes), `edit` (what a dimension, a drag or Align
//! changes in the draft: every change is worked out on a copy of the family, solved for the type previewed, and sent as one `family` command,
//! so it is one step of the document's history and the core says again what it refuses) and `shown` (the marks of the view shown).

use bimcraft_core::family::views::Which;
use bimcraft_core::family::{DimKind, DimRef};
use bimcraft_core::ids::Guid;

mod edit;
pub mod geom;
pub mod pick;
mod shown;

pub use edit::{OVER, Refusal, apply_edits, number_text, patch_between, said};
pub use shown::Shown;

/// The tool in hand: a dimension of a kind, or Align.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tool {
    Dimension(DimKind),
    Align,
    /// Pivot, on the reference line or plane selected: the next click pins it.
    Pivot(Guid),
}

/// What Align did, waiting for its padlock: the reference, what moved onto it, where the padlock stands (the family's axes) and the view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AlignLock {
    pub reference: DimRef,
    pub target: DimRef,
    pub at: [f64; 3],
    pub which: Which,
}

/// What was being done when the constraints could not hold, which Remove Constraints does again once they are off.
#[derive(Clone, Debug, PartialEq)]
pub enum Retry {
    /// A plane dragged to an offset along its normal.
    Drag(Guid, f64),
    /// Align, of the second reference onto the first.
    Align(AlignLock),
    /// Any other change, as a `family` command's patch: what a Modify tool or Family Types asked.
    Patch(serde_json::Value),
}

/// "Constraints are not satisfied": why, the dimensions in it (by GUID), and what was being done.
#[derive(Clone, Debug, PartialEq)]
pub struct Unsatisfied {
    pub message: String,
    pub dims: Vec<Guid>,
    pub retry: Retry,
}

/// Create Parameter, for the selected dimension's label: the Parameter Properties a label needs.
pub struct Creating {
    pub dim: Guid,
    pub name: rune::TextEdit,
    pub instance: bool,
    pub reporting: bool,
    pub error: Option<String>,
}

/// What a document keeps for its dimensions.
pub struct Dims {
    /// The tool in hand, and the references it has picked (Align's first one too).
    pub tool: Option<Tool>,
    pub picked: Vec<DimRef>,
    /// Align's padlock, waiting to be clicked.
    pub align_lock: Option<AlignLock>,
    pub unsatisfied: Option<Unsatisfied>,
    pub creating: Option<Creating>,
    /// The marks of the view shown.
    pub shown: Shown,
    /// The box a stale handler of the Create Parameter dialog writes to while the dialog is not open: never read.
    pub scratch: rune::TextEdit,
}

impl Default for Dims {
    fn default() -> Dims {
        Dims {
            tool: None,
            picked: Vec::new(),
            align_lock: None,
            unsatisfied: None,
            creating: None,
            shown: Shown::default(),
            scratch: rune::TextEdit::new(""),
        }
    }
}

impl Dims {
    /// Every tool put down.
    pub fn drop_tools(&mut self) {
        self.tool = None;
        self.picked.clear();
        self.align_lock = None;
    }
}

#[cfg(test)]
mod tests;
