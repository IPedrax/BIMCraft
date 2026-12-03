//! Slice 6: the Create and Modify tools of the family document (egui's `editor/modify.rs`, `drag_move.rs`, `clipboard.rs`, `measure.rs`,
//! `nested.rs` and the reference plane and line tools of `views.rs`): Reference Plane and Reference Line, symbolic lines, connectors,
//! Component (a nested family placed by a click), Move, Copy, Rotate, Mirror, Scale, Offset, the drag that moves the selection (Ctrl:
//! copies it), the Clipboard and Measure. This is the part that needs no window.
//!
//! What a document keeps for them is `Tools`: the tool in hand (`Hand`) with the points clicked so far, the Options Bar's switches and
//! boxes, what the clipboard holds, and the press or drag now held. Egui changes its draft's text fields; here every edit makes a `Family`
//! with the core's help (`edit.rs`: `Family::move_by`, `copies`, `transformed`, `paste`) and `edit::put` makes the draft that family, one
//! `family` command, so each edit is one step of the document's history and the core's own checks refuse a family that would not build.
//! `modify.rs` is the Modify tools as pure state machines, `create.rs` what the Create tools make, `clip.rs` the clipboard, `measure.rs`
//! Measure, `reading.rs` what a tool reads of the view shown and the marks it lays over it, `click.rs` and `hand.rs` the document's side:
//! a click, a drag, a copy and a paste, as methods of `FamilyDoc` (all named `tool_...`, so no other slice's name meets them).

use bimcraft_core::family::views::Which;
use bimcraft_core::geom::P2;
use rune::TextEdit;

use super::select::{Picked, Pt};
use crate::lang::t;

mod click;
pub mod clip;
pub mod create;
pub mod edit;
mod hand;
mod make;
pub mod measure;
pub mod modify;
mod reading;

pub use clip::{Held, Pasting};
pub use hand::Paste;
pub use measure::Measuring;
pub use modify::{Options, Tool};
pub use reading::{Marks, Reading, marks};

/// The tool in hand, with the points clicked so far (the view's millimetres).
#[derive(Clone, Debug)]
pub enum Hand {
    Modify(Tool),
    /// Reference Plane, or (`line`) Reference Line: its first click once made.
    Datum {
        line: bool,
        first: Option<P2>,
    },
    Measure(Measuring),
    /// Component: the nested family and type it places.
    Component {
        family: String,
        type_name: String,
    },
    /// Paste from Clipboard, the copies following the pointer (boxed: a clip holds a whole family, far larger than the other hands).
    Paste(Box<Pasting>),
}

impl Hand {
    /// What the status line asks for while it is in hand.
    pub fn prompt(&self, o: &Options) -> String {
        let says = |s: &str| t(s).to_string();
        match self {
            Hand::Modify(tool) => says(modify::prompt(tool, o)),
            Hand::Datum { line: false, first: None } => says("Reference Plane: click where its line begins."),
            Hand::Datum { line: false, .. } => says("Reference Plane: click where its line ends (Shift keeps it square)."),
            Hand::Datum { line: true, first: None } => says("Reference Line: click where it begins."),
            Hand::Datum { line: true, .. } => says("Reference Line: click where it ends (Shift keeps it square)."),
            Hand::Measure(m) if m.first.is_some() => says("Measure: click the second point."),
            Hand::Measure(_) => says("Measure: click the first point."),
            Hand::Component { .. } => says("Component: click where the instance goes. Esc puts the tool down."),
            Hand::Paste(_) => says("Click where the pasted elements go. Esc cancels."),
        }
    }

    /// The hand as it was when it was picked, nothing clicked: what another view starts from.
    fn fresh(self) -> Hand {
        match self {
            Hand::Modify(tool) => Hand::Modify(tool.fresh()),
            Hand::Datum { line, .. } => Hand::Datum { line, first: None },
            Hand::Measure(_) => Hand::Measure(Measuring::default()),
            other => other,
        }
    }
}

/// A press on an element with no tool in hand: a drag from it moves the selection.
#[derive(Clone, Copy, Debug)]
pub struct Pressed {
    pub from: Pt,
    pub hit: Picked,
}

/// The selection being dragged: where the button went down, where the pointer is now (canvas points), and what moves.
#[derive(Clone, Debug)]
pub struct MoveDrag {
    pub from: Pt,
    pub to: Pt,
    pub items: Vec<Picked>,
}

/// What a document keeps for its tools.
pub struct Tools {
    pub hand: Option<Hand>,
    /// The view the points clicked were clicked in: another shown, the tool starts again.
    pub view: Which,
    /// The selection a Modify tool last saw: changed otherwise (a click, Delete), the points clicked are let go.
    pub seen: Vec<Picked>,
    pub options: Options,
    /// Rotate's typed angle, Scale's typed factor and Offset's distance, as the Options Bar's boxes hold them.
    pub angle: TextEdit,
    pub factor: TextEdit,
    pub offset: TextEdit,
    /// What Copy or Cut last took, which Paste puts.
    pub held: Option<Held>,
    /// The text a copy left for the system clipboard, once: the window reaches the clipboard, so a handler only queues it.
    pub clip_out: Option<String>,
    /// Where the pointer is over the canvas, and whether Shift is held: what a tool's preview is drawn to.
    pub pointer: Option<Pt>,
    pub shift: bool,
    pub pressed: Option<Pressed>,
    pub moving: Option<MoveDrag>,
}

impl Default for Tools {
    fn default() -> Tools {
        Tools {
            hand: None,
            view: Which::Plan,
            seen: Vec::new(),
            options: Options::default(),
            angle: TextEdit::new(""),
            factor: TextEdit::new("2"),
            offset: TextEdit::new("300"),
            held: None,
            clip_out: None,
            pointer: None,
            shift: false,
            pressed: None,
            moving: None,
        }
    }
}

#[cfg(test)]
mod tests;
