//! Slice 8: sketch mode of the family document (egui's `editor/sketch.rs`, `sketch_dims.rs` and the parts of the project's `sketch.rs` a family
//! uses): Create > Extrusion, Blend, Revolve, Sweep and Swept Blend, solid or void, sketched on the work plane in a plan, an elevation or {3D};
//! Edit Extrusion and the others on a form drawn again; Finish Edit Mode, which checks the lines as the core does and puts the form in the
//! draft as one step of its history, and Cancel Edit Mode, which leaves the draft as it was. While a sketch is open the canvas is the
//! sketch's (`ui/family/sketch.rs`): its clicks draw, with the core's shapes (`bimcraft_core::draw`) and the core's snapping
//! (`snap::among`, over `Family::sketch_targets`).
//!
//! This module holds what needs no window: `lines.rs` the lines on screen (picked, wrong, a grip dragged), `form.rs` the form being sketched
//! and what a click does to it, `plane.rs` where its plane is on screen, `finish.rs` starting, Finish and Cancel, and `dims.rs` the
//! dimensions made while sketching. The handlers are `app/family/sketch.rs`'s.
//!
//! The project's own sketch (a floor's boundary, a roof's footprint, a shaft's opening) is `boundary.rs`, over this module's `FormSketch`:
//! its lines, tools, boxes and history, with the form's own fields left unused.

mod dims;
mod finish;
mod form;
mod lines;
pub mod plane;

#[cfg(test)]
mod tests;

pub use finish::friendly;
pub use form::{AXIS, Dimensioning, Fields, FormSketch, GALLERY, Part, REACH, SketchField, expr_text, is_axis, number_text, text_expr};
pub use lines::{Drag, Lines};

/// What a document keeps for sketch mode: the form being sketched, and Chain, which the Options Bar keeps for the document.
pub struct Sketch {
    pub form: Option<FormSketch>,
    pub chain: bool,
}

impl Default for Sketch {
    fn default() -> Sketch {
        Sketch { form: None, chain: true }
    }
}

impl Sketch {
    /// A form is being sketched: the canvas and the keys are the sketch's.
    pub fn open(&self) -> bool {
        self.form.is_some()
    }
}
