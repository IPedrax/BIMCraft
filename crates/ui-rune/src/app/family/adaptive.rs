//! The adaptive modelling view in the app (slice 9): making a family adaptive, and what the pointer, the wheel, the keys and the tool
//! buttons do to the document's definition and to the view. Every change is `adaptive_edit`: the definition as the view has it is copied,
//! the modeller changes the copy (`family/adaptive/modeller.rs`), and if it differs the copy is committed as one `family {adaptive}`
//! command on the draft, so Undo takes it back and a refusal is the core's words in the status strip. A drag moves a working copy and
//! commits it once, when the press is let go. `place.rs` is the Test Placement (Replay, Capture, Apply and Place Instance) and `project.rs`
//! the project's Component tool placing an adaptive family by its points.

use bimcraft_core::adaptive::{Definition, four_point_panel};
use rune::{Key, KeyEvent, TextEdit};

use crate::app::App;
use crate::family::FamilyDoc;
use crate::family::adaptive::{Draw, Ended, Modeller, Seen, make_adaptive, selected, work_planes};
use crate::family::select::Pt;
use crate::lang::{t, tf};
use crate::select::Rubber;

mod place;
mod project;

#[cfg(test)]
mod tests;

fn finite(p: Pt) -> bool {
    p.0.is_finite() && p.1.is_finite()
}

impl App {
    /// Make Family Adaptive, or with `four_point` the Four-Point Panel: the family of the document shown is placed by its points from now
    /// on, and the window shows its modelling view. False when it is adaptive already, or no document is shown.
    pub fn family_make_adaptive(&mut self, four_point: bool) -> bool {
        let Some(doc) = self.families.active_doc_mut() else { return false };
        if doc.is_adaptive() {
            return false;
        }
        // The window shows the sketch, which has no camera over an adaptive family's {3D}.
        if doc.sketching() {
            self.message = Some(t("Finish or cancel the sketch first.").to_string());
            return false;
        }
        let d = if four_point { four_point_panel() } else { Definition::default() };
        if let Err(why) = doc.set_adaptive(&d) {
            self.message = Some(why);
            return false;
        }
        self.message = None;
        self.family_show_3d();
        true
    }

    /// One edit of the definition: `change` works on a copy of it with the modeller, the evaluation and the planes the view has; a copy that
    /// differs is committed as one command, and what the core refuses is the message. What `change` refuses is the message too. True when
    /// the definition changed.
    fn adaptive_edit(&mut self, change: impl FnOnce(&mut Modeller, &mut Definition, &Seen) -> Result<(), String>) -> bool {
        let Some(doc) = self.families.active_doc_mut().filter(|d| d.modelling()) else { return false };
        doc.refresh_adaptive();
        let a = &mut doc.adaptive;
        let Some(seen) = a.seen.as_ref() else { return false };
        let mut d = seen.basis.d.clone();
        let outcome = change(&mut a.modeller, &mut d, seen);
        let changed = d != seen.basis.d;
        let result = match outcome {
            Err(why) => Err(why),
            Ok(()) if changed => doc.set_adaptive(&d),
            Ok(()) => Ok(()),
        };
        doc.refresh_adaptive();
        match result {
            Ok(()) => {
                if changed {
                    self.message = None;
                }
                changed
            }
            Err(why) => {
                self.message = Some(why);
                false
            }
        }
    }

    /// The canvas has laid out at `w` x `h` points.
    pub fn family_adaptive_resize(&mut self, w: f32, h: f32) {
        if let Some(doc) = self.families.active_doc_mut()
            && doc.adaptive.modeller.resize(w, h)
        {
            doc.refresh_adaptive();
        }
    }

    /// The pointer is at `x`, `y` over the canvas, Shift held or not: what a click there would take lights.
    pub fn family_adaptive_hover(&mut self, x: f32, y: f32, shift: bool) {
        let Some(doc) = self.families.active_doc_mut().filter(|d| d.modelling()) else { return };
        doc.refresh_adaptive();
        let a = &mut doc.adaptive;
        if let Some(seen) = &a.seen {
            let at = finite((x, y)).then_some((x, y));
            a.modeller.hover(&seen.eval, seen.basis.planes(), at, shift);
        }
    }

    /// The pointer left the canvas.
    pub fn family_adaptive_leave(&mut self) {
        if let Some(doc) = self.families.active_doc_mut() {
            let m = &mut doc.adaptive.modeller;
            (m.cursor, m.hovered, m.lit) = (None, None, None);
        }
    }

    /// The wheel: closer (`factor` above 1) about the point under the pointer.
    pub fn family_adaptive_zoom(&mut self, x: f32, y: f32, factor: f64) {
        let Some(doc) = self.families.active_doc_mut().filter(|d| d.modelling()) else { return };
        doc.refresh_adaptive();
        let a = &mut doc.adaptive;
        if let Some(seen) = &a.seen {
            a.modeller.zoom(&seen.eval, (x, y), factor);
        }
    }

    /// A press of the primary button at `at`: what the drag that follows would do (a gizmo arrow, a point, a box, or the view).
    pub fn family_adaptive_press(&mut self, at: Pt, shift: bool) {
        let Some(doc) = self.families.active_doc_mut().filter(|d| d.modelling()) else { return };
        doc.refresh_adaptive();
        if doc.adaptive.work.is_some() {
            doc.adaptive.set_work(None);
            doc.refresh_adaptive();
        }
        let a = &mut doc.adaptive;
        if let Some(seen) = &a.seen {
            a.modeller.press(&seen.basis.d, &seen.eval, seen.basis.planes(), at, shift);
        }
    }

    /// The press held at `from` is at `to`: a point dragged moves on a working copy of the definition, which the view shows; a box is
    /// sized; or the view turns.
    pub fn family_adaptive_drag(&mut self, from: Pt, to: Pt, shift: bool) {
        let Some(doc) = self.families.active_doc_mut().filter(|d| d.modelling()) else { return };
        doc.refresh_adaptive();
        let a = &mut doc.adaptive;
        let Some(seen) = a.seen.as_ref() else { return };
        let mut d = seen.basis.d.clone();
        if a.modeller.drag(&mut d, &seen.eval, from, to, shift) {
            a.set_work(Some(d));
        }
        doc.refresh_adaptive();
    }

    /// The press is let go: a point dragged is committed (one command), a box takes what it holds, and a press that hardly moved is a
    /// click with the tool in hand.
    pub fn family_adaptive_release(&mut self, from: Pt, to: Pt, shift: bool, ctrl: bool) {
        let ended = {
            let Some(doc) = self.families.active_doc_mut().filter(|d| d.modelling()) else { return };
            if !(finite(from) && finite(to)) {
                doc.adaptive.modeller.cancel_press();
                doc.adaptive.set_work(None);
                doc.refresh_adaptive();
                return;
            }
            doc.refresh_adaptive();
            doc.adaptive.modeller.finish()
        };
        match ended {
            Ended::Camera | Ended::Box(None) => {}
            Ended::Point => self.adaptive_commit_work(),
            Ended::Box(Some(band)) => self.adaptive_take_box(band, shift, ctrl),
            Ended::Click => {
                self.adaptive_edit(|m, d, seen| m.click(d, &seen.eval, seen.basis.planes(), to, shift, ctrl));
            }
        }
    }

    /// The press was cancelled: what it began is dropped, a working copy with it.
    pub fn family_adaptive_cancel(&mut self) {
        if let Some(doc) = self.families.active_doc_mut() {
            doc.adaptive.modeller.cancel_press();
            doc.adaptive.set_work(None);
            doc.refresh_adaptive();
        }
    }

    /// The working copy of a point dragged is the definition, as one step of the document's history.
    fn adaptive_commit_work(&mut self) {
        let Some(doc) = self.families.active_doc_mut() else { return };
        let Some(d) = doc.adaptive.work.clone() else { return };
        let result = doc.set_adaptive(&d);
        if result.is_err() {
            doc.adaptive.set_work(None);
        }
        doc.refresh_adaptive();
        match result {
            Ok(()) => self.message = None,
            Err(why) => self.message = Some(why),
        }
    }

    /// A box let go selects what it takes: Ctrl adds it to the selection, Shift takes it away, else it is the selection.
    fn adaptive_take_box(&mut self, band: Rubber, shift: bool, ctrl: bool) {
        let Some(doc) = self.families.active_doc_mut().filter(|d| d.modelling()) else { return };
        doc.refresh_adaptive();
        let a = &mut doc.adaptive;
        if let Some(seen) = &a.seen {
            a.modeller.take_box(&seen.eval, band, shift, ctrl);
        }
    }

    /// A press of the middle button at `at` begins to move the camera: it turns the view with Shift (`orbit`, as Revit's), else pans.
    pub fn family_adaptive_grab(&mut self, at: Pt, orbit: bool) {
        let Some(doc) = self.families.active_doc_mut().filter(|d| d.modelling()) else { return };
        doc.refresh_adaptive();
        let a = &mut doc.adaptive;
        if let Some(seen) = &a.seen {
            a.modeller.grab_camera(&seen.eval, at, orbit);
        }
    }

    /// The pointer has travelled `dx`, `dy` points since the press that moves the camera.
    pub fn family_adaptive_camera(&mut self, dx: f32, dy: f32) {
        if let Some(doc) = self.families.active_doc_mut() {
            doc.adaptive.modeller.drag_camera(dx, dy);
        }
    }

    /// The press that moved the camera is let go.
    pub fn family_adaptive_let_go(&mut self) {
        if let Some(doc) = self.families.active_doc_mut() {
            doc.adaptive.modeller.let_go();
        }
    }

    /// The tool in hand is `tool` (Modify, Point Element, Line, or Move or Copy before their first click).
    pub fn family_adaptive_tool(&mut self, tool: Draw) {
        if let Some(doc) = self.families.active_doc_mut() {
            doc.adaptive.modeller.set_tool(tool);
        }
    }

    /// Rotate in hand, about the centre of what is selected. False when nothing selected has a place.
    pub fn family_adaptive_rotate(&mut self) -> bool {
        let Some(doc) = self.families.active_doc_mut().filter(|d| d.modelling()) else { return false };
        doc.refresh_adaptive();
        let a = &mut doc.adaptive;
        match &a.seen {
            Some(seen) => a.modeller.start_rotate(&seen.eval),
            None => false,
        }
    }

    /// Make Adaptive, a toggle: the points selected become placement points, numbered in the order selected; adaptive already, they go
    /// back to reference points and the numbers close up.
    pub fn family_adaptive_make(&mut self) -> bool {
        self.adaptive_edit(|m, d, seen| {
            let (points, _) = selected(&seen.eval, &m.selection);
            make_adaptive(d, &points)
        })
    }

    /// Create Form: a solid, or with `void` a void, of the lines selected: one closed profile extruded the Depth, two or more lofted.
    pub fn family_adaptive_form(&mut self, void: bool) -> bool {
        self.adaptive_edit(|m, d, seen| {
            let lines = selected(&seen.eval, &m.selection).1;
            if lines.is_empty() {
                return Ok(());
            }
            m.create_form(d, &lines, void)
        })
    }

    /// Delete: what is selected goes, with what depends on it.
    pub fn family_adaptive_delete(&mut self) -> bool {
        self.adaptive_edit(|m, d, _| {
            m.delete(d);
            Ok(())
        })
    }

    /// Placement Plane's next entry: the work plane Point Element and Line draw on steps through the list the family offers.
    pub fn family_adaptive_next_plane(&mut self) {
        let Some(doc) = self.families.active_doc_mut().filter(|d| d.modelling()) else { return };
        doc.refresh_adaptive();
        let a = &mut doc.adaptive;
        let Some(seen) = &a.seen else { return };
        let list = work_planes(&seen.basis.d, seen.basis.planes());
        if list.is_empty() {
            return;
        }
        let next = list.iter().position(|(p, _)| *p == a.modeller.work_plane).map_or(0, |i| (i + 1) % list.len());
        if let Some((plane, _)) = list.into_iter().nth(next) {
            a.modeller.work_plane = plane;
            a.modeller.picking_plane = false;
        }
    }

    /// Work Plane > Set: the next click picks the plane under it.
    pub fn family_adaptive_pick_plane(&mut self) {
        if let Some(doc) = self.families.active_doc_mut() {
            doc.adaptive.modeller.picking_plane = true;
        }
    }

    /// Work Plane > Show: the work plane drawn, tinted, with a grid on it; on or off.
    pub fn family_adaptive_show_plane(&mut self) {
        if let Some(doc) = self.families.active_doc_mut() {
            let m = &mut doc.adaptive.modeller;
            m.show_work_plane = !m.show_work_plane;
        }
    }

    /// The Depth box of Create Form: what is typed in it.
    pub fn family_depth_edit(&mut self) -> &mut TextEdit {
        match self.families.active_doc_mut() {
            Some(doc) => &mut doc.adaptive.depth_edit,
            None => &mut self.palette.scratch,
        }
    }

    /// Enter in the Depth box: a number of millimetres above nothing, else the box goes back to the depth in force.
    pub fn family_depth_commit(&mut self) {
        let Some(doc) = self.families.active_doc_mut() else { return };
        let typed = doc.adaptive.depth_edit.text.trim().to_string();
        match typed.parse::<f64>() {
            Ok(x) if x.is_finite() && x > 0.0 && x <= 100_000.0 => {
                doc.adaptive.modeller.depth = x;
                self.message = None;
            }
            _ => {
                doc.adaptive.depth_edit = TextEdit::new(doc.adaptive.modeller.depth.to_string());
                self.message = Some(tf("`{}` is not a {}", &[&typed, "depth"]));
            }
        }
    }

    /// Enter, Escape and Delete in the modelling view: a chain ends open, a tool is put down, a selection goes, what is selected is
    /// deleted. False when the key is nobody's here, so the document's own keys have it.
    pub(super) fn adaptive_key(&mut self, key: &KeyEvent) -> bool {
        if key.mods.cmd || !self.families.active_doc().is_some_and(FamilyDoc::modelling) {
            return false;
        }
        let mut handled = false;
        match &key.key {
            Key::Enter => {
                self.adaptive_edit(|m, d, _| {
                    handled = m.enter(d);
                    Ok(())
                });
            }
            Key::Escape if self.letters.is_empty() => {
                self.adaptive_edit(|m, d, _| {
                    handled = m.escape(d);
                    Ok(())
                });
            }
            Key::Delete => {
                self.adaptive_edit(|m, d, _| {
                    handled = m.delete(d);
                    Ok(())
                });
            }
            _ => {}
        }
        handled
    }
}
