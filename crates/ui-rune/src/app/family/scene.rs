//! The family window's {3D} and its view control bar in the app (slice 3): showing {3D}, asking its threads, and what the pointer, the wheel
//! and the camera's buttons do to the picture and to the selection; the Detail Level, Preview Visibility and Temporary Hide/Isolate (HH, HC,
//! HI, IC, HR) that every view of the document takes. The staging and the picking are `family::scene`'s: this reaches the document shown.

use std::sync::Arc;

use bimcraft_core::graphics::Detail;
use bimcraft_core::shortcuts::Target;

use crate::app::{App, CLICK};
use crate::family::scene::{Asked, picked_of, void_of};
use crate::family::select::{How, Pt};
use crate::keys::Step;
use crate::lang::t;

fn finite(p: Pt) -> bool {
    p.0.is_finite() && p.1.is_finite()
}

impl App {
    /// Shows {3D}, the seventh view of the document shown.
    pub fn family_show_3d(&mut self) {
        if let Some(doc) = self.families.active_doc_mut() {
            doc.scene.on = true;
            (doc.views.hover, doc.views.rubber) = (None, None);
            // A tool of slice 6 or 7 works in a plan or an elevation: left in hand it would switch the {3D} handles off until Escape.
            doc.tool_down();
            doc.dims.drop_tools();
        }
        self.ask_family_scene();
    }

    /// Asks the threads for {3D} of the document shown: the family staged (again, when what it shows changed), then its picture, the parts
    /// selected tinted. Nothing is asked while another view is shown.
    pub(super) fn ask_family_scene(&mut self) {
        let Some(doc) = self.families.active_doc_mut() else { return };
        if !doc.scene.on {
            return;
        }
        // An adaptive family's {3D} is its modelling view (slice 9): nothing is staged, its evaluation is brought up to date.
        if doc.is_adaptive() {
            doc.refresh_adaptive();
            return;
        }
        let (model, name, type_name) = (Arc::clone(doc.model()), doc.name(), doc.preview_type());
        let void = doc.family().and_then(|f| void_of(&doc.selection, f));
        doc.scene.ask(&model, &name, &type_name, void);
        doc.scene.paint(&doc.selection);
    }

    /// The {3D} canvas has laid out at `w` x `h` points.
    pub fn family_scene_resize(&mut self, w: f32, h: f32) {
        if self.families.active_doc_mut().is_some_and(|d| d.scene.orbit.resize(w, h)) {
            self.ask_family_scene();
        }
    }

    /// The wheel: closer (`factor` above 1) about the point under the pointer.
    pub fn family_scene_zoom(&mut self, x: f32, y: f32, factor: f64) {
        if let Some(doc) = self.families.active_doc_mut() {
            doc.scene.orbit.zoom((x, y), factor);
        }
        self.ask_family_scene();
    }

    /// The pointer is at `x`, `y` over the picture: the part it shows there is tinted.
    pub fn family_scene_hover(&mut self, x: f32, y: f32) {
        let at = finite((x, y)).then_some((x, y));
        if self.families.active_doc_mut().is_some_and(|d| d.scene.hover_at(at)) {
            self.ask_family_scene();
        }
    }

    /// The pointer left the picture.
    pub fn family_scene_leave(&mut self) {
        if self.families.active_doc_mut().is_some_and(|d| d.scene.hover_at(None)) {
            self.ask_family_scene();
        }
    }

    /// A press at `at` begins to move the camera: it orbits round the point of the surface under it (the primary button, and Shift with the
    /// middle one, as Revit's), or pans.
    pub fn family_scene_grab(&mut self, at: Pt, orbit: bool) {
        if let Some(doc) = self.families.active_doc_mut().filter(|_| finite(at)) {
            doc.scene.orbit.grab(at, orbit);
            doc.scene.dragged = false;
        }
    }

    /// The pointer has travelled `dx`, `dy` points since the press: the camera follows. The primary button's press is a click until it has
    /// travelled past one, so a hand that only shakes moves nothing.
    pub fn family_scene_drag(&mut self, dx: f32, dy: f32, primary: bool) {
        if !(dx.is_finite() && dy.is_finite()) || (primary && dx.hypot(dy) <= CLICK) {
            return;
        }
        if let Some(doc) = self.families.active_doc_mut() {
            doc.scene.orbit.drag(dx, dy);
            doc.scene.dragged = true;
        }
        self.ask_family_scene();
    }

    /// The press that moved the camera is let go.
    pub fn family_scene_release(&mut self) {
        if let Some(doc) = self.families.active_doc_mut() {
            doc.scene.orbit.release();
        }
    }

    /// A press that began at `from` ended at `to`: a click if it hardly moved, which selects the form or nested instance the picture shows
    /// there, as a click in a plan does (a plain click on nothing lets the selection go); a drag has turned the camera and selects nothing.
    pub fn family_scene_click(&mut self, from: Pt, to: Pt, how: How) {
        if !finite(from) || !finite(to) || (to.0 - from.0).hypot(to.1 - from.1) > CLICK {
            return;
        }
        let Some(doc) = self.families.active_doc_mut() else { return };
        // A press that turned the camera and came back to where it began is still no click.
        if std::mem::take(&mut doc.scene.dragged) {
            return;
        }
        let found: Vec<_> = doc.scene.pick(to.0, to.1).map(picked_of).into_iter().collect();
        doc.selection.apply(&found, how);
        self.ask_family_scene();
    }

    /// The document's Detail Level: what each of its views draws its forms and symbols at.
    pub fn family_detail(&mut self, detail: Detail) {
        if let Some(doc) = self.families.active_doc_mut() {
            doc.scene.display.detail = detail;
        }
        self.ask_family_view();
        self.ask_family_scene();
    }

    /// Preview Visibility, on or off: the family as placed, the forms its type hides left out rather than ghosted.
    pub fn family_preview_visibility(&mut self) {
        if let Some(doc) = self.families.active_doc_mut() {
            doc.scene.display.preview = !doc.scene.display.preview;
        }
        self.ask_family_view();
        self.ask_family_scene();
    }

    /// Temporary Hide/Isolate on what is selected, or Reset: the selection goes, as the project's does. Why not, when nothing is selected,
    /// is said in the strip, where the window's messages are.
    pub fn family_temp(&mut self, asked: Asked) -> bool {
        let Some(doc) = self.families.active_doc_mut() else { return false };
        let Some(family) = doc.family().cloned() else { return false };
        let done = doc.scene.display.temp.apply(asked, &family, &doc.selection);
        match done {
            Ok(()) => {
                if asked != Asked::Reset {
                    doc.selection.clear();
                }
                self.message = None;
            }
            Err(why) => self.message = Some(t(why).to_string()),
        }
        self.ask_family_view();
        self.ask_family_scene();
        done.is_ok()
    }

    /// A plain letter or digit typed over the family window: true when it belongs to a shortcut (it waits for the next letter, or it ran
    /// one), so the window's own keys leave it. HH, HC, HI, IC and HR are the document's Temporary Hide/Isolate, and ZF Zoom to Fit; RP, CM,
    /// ME, MV, CO, RO, RE, OF, MM and DM start slice 6's tools, AL and DI slice 7's (DI is the sketch's Aligned Dimension while a form is
    /// sketched); MD and PP are the ribbon's Modify and Properties; the project's other shortcuts do nothing here.
    pub fn family_type(&mut self, c: char) -> bool {
        // What was waiting and this letter: the code that ran, which tells MM from DM (the core's table gives both to `mirror`).
        let code = format!("{}{}", self.letters.text(), c.to_ascii_uppercase());
        match self.letters.push(c, self.now) {
            Step::Waiting => true,
            Step::Run(Target::Desktop(label)) => {
                match label {
                    "Temporary Hide Element" => self.family_temp(Asked::Hide { category: false }),
                    "Temporary Hide Category" => self.family_temp(Asked::Hide { category: true }),
                    "Temporary Isolate Element" => self.family_temp(Asked::Isolate { category: false }),
                    "Temporary Isolate Category" => self.family_temp(Asked::Isolate { category: true }),
                    "Reset Temporary Hide/Isolate" => self.family_temp(Asked::Reset),
                    "Zoom to Fit" => {
                        self.family_fit();
                        true
                    }
                    // Slice 6's tools: MM and DM.
                    other => self.family_tool_label(other),
                };
                true
            }
            // Aligned Dimension (DI) and Align (AL) are the core's `dimension` and `align` commands, slice 7's here: before slice 6's arm,
            // which takes every other command.
            Step::Run(Target::Command("dimension")) => {
                // While a form is sketched DI is the sketch's own Aligned Dimension (slice 8), which makes the dimension the sketch keeps.
                if self.family_sketching() {
                    self.family_sketch_dimension(bimcraft_core::family::DimKind::Aligned);
                } else {
                    self.family_dimension_tool(bimcraft_core::family::DimKind::Aligned);
                }
                true
            }
            Step::Run(Target::Command("align")) => {
                self.family_align_tool();
                true
            }
            // Slice 6's tools: RP, CM, ME, MV, CO, RO, RE, OF, MM and DM are the core commands' shortcuts.
            Step::Run(Target::Command(id)) => {
                self.family_tool_command(id, &code);
                true
            }
            Step::Nothing => false,
        }
    }
}

#[cfg(test)]
mod tests;
