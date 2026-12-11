//! Slice 9, adaptive families (egui's `adaptive_view.rs`, the modelling edits of `adaptive_editor.rs` and the Test Placement panel of
//! `editor/document.rs`): an adaptive family's document shows a modelling view in place of {3D}, where Point Element and Line draw on a
//! work plane, Make Adaptive numbers the points selected, Create Form makes a solid or a void of the lines selected, a point is dragged
//! over its plane or along a gizmo arrow, and Move, Copy and Rotate take the selection from two clicks. Every edit is one `family
//! {adaptive}` command on the draft's own session, so the document's Undo and Redo take it back; a drag previews on a working copy of the
//! definition and commits once, on release. The pure part is here and needs no window: `modeller.rs` (the tool, the selection and what a
//! press, a drag and a click do), `edits.rs` (what each edit does to a `Definition`), `geometry.rs` (what the view frames) and `doc.rs`
//! (what a `FamilyDoc` reads of its adaptive side and the one command that changes it). The handlers are `app/family/adaptive.rs`, the
//! canvas and the bars `ui/family/adaptive.rs`.
//!
//! The Properties rows of a point (Revit's Constraints, Adaptive Component and Graphics groups, the "=" Associate Family Parameter) are
//! slice 4's: they read `doc.adaptive.modeller.selection` and change the definition through `FamilyDoc::set_adaptive`.

use std::collections::BTreeMap;
use std::sync::Arc;

use bimcraft_core::adaptive::{Definition, Evaluation};
use bimcraft_core::family::{Planes, RefLine, RefPlane, Val};
use bimcraft_core::ids::Id;
use bimcraft_core::model::Model;
use rune::TextEdit;
use serde_json::Value;

mod doc;
mod edits;
mod geometry;
mod modeller;

pub use edits::{make_adaptive, movable, selected, selection_centre, work_planes};
pub use geometry::{ARROW, PLANE_REACH, extent, fit, room};
pub use modeller::{Drag, Draw, Ended, Modeller, arrow_at, screen_of, shown_at};

/// What an edit of the modelling view reads: the definition as it stands (a drag's working copy, else the draft's), the values of the type
/// previewed and the family's reference planes and lines, all owned so a handler holds them while it changes the document.
#[derive(Clone)]
pub struct Basis {
    pub d: Definition,
    pub values: BTreeMap<String, Val>,
    pub planes: Vec<RefPlane>,
    pub lines: Vec<RefLine>,
}

impl Basis {
    /// The family's planes and lines, as a work plane's frame is worked out from.
    pub fn planes(&self) -> Planes<'_> {
        Planes { planes: &self.planes, lines: &self.lines }
    }

    /// The definition evaluated, with its own test placement.
    pub fn evaluate(&self) -> Evaluation {
        self.d.evaluate(&self.values, &self.d.preview)
    }
}

/// The evaluation the view draws and picks in, kept while nothing it was made from changed: the draft's model (the same `Arc`), the type
/// previewed and what the document says changed besides (`Adaptive::revision`: a drag's working copy, the instance parameters replayed).
pub struct Seen {
    model: Arc<Model>,
    type_name: String,
    revision: u64,
    pub basis: Basis,
    pub eval: Evaluation,
}

/// What a document keeps for its adaptive side.
pub struct Adaptive {
    /// The modelling view: its camera, tool, selection and the press now held.
    pub modeller: Modeller,
    /// The instance the document was opened on (Edit Family on a selected instance), which Replay Instance reads.
    pub source: Option<Id>,
    /// The instance whose placement the test placement is now (Replay Instance), which Apply to Instance gives it back to.
    pub replay: Option<Id>,
    /// The instance parameters of the instance replayed, over the type's: what the definition is evaluated with.
    pub params: BTreeMap<String, Value>,
    /// What is typed in the Depth box of Create Form.
    pub depth_edit: TextEdit,
    /// A drag's working copy of the definition, shown while the press is held and committed on release.
    pub work: Option<Definition>,
    /// Counts the changes the model does not say: the working copy and the parameters replayed.
    pub revision: u64,
    pub seen: Option<Seen>,
}

impl Default for Adaptive {
    fn default() -> Adaptive {
        Adaptive {
            modeller: Modeller::default(),
            source: None,
            replay: None,
            params: BTreeMap::new(),
            depth_edit: TextEdit::new("300"),
            work: None,
            revision: 0,
            seen: None,
        }
    }
}

impl Adaptive {
    /// A drag's working copy changed (or let go): what the view shows is made again.
    pub fn set_work(&mut self, work: Option<Definition>) {
        self.work = work;
        self.revision = self.revision.wrapping_add(1);
    }

    /// The instance parameters the definition is evaluated with are these.
    pub fn set_params(&mut self, params: BTreeMap<String, Value>) {
        self.params = params;
        self.revision = self.revision.wrapping_add(1);
    }

    /// Zoom to Fit: the camera frames the family again when the view is next made.
    pub fn reframe(&mut self) {
        self.modeller.reframe();
    }
}

#[cfg(test)]
mod tests;
