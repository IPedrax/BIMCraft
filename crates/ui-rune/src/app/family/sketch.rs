//! The family window's sketch mode in the app (slice 8): starting a sketch (Create > Extrusion and the others, Edit Extrusion and the
//! others), what the pointer does over the sketch's canvas (hover and snap, a click, a grip dragged, a box), Finish Edit Mode and Cancel
//! Edit Mode, the Draw panel's tools and the Options Bar's boxes, and the keys (Ctrl+Z, Delete and Escape are the sketch's while it is open).
//! The sketch itself, its plane and its checks are `family::sketch`'s: this reaches the document shown and the view it is drawn in.

use std::sync::Arc;

use bimcraft_core::curves::Curve;
use bimcraft_core::draw::Shape;
use bimcraft_core::family::forms::{FormKind, MAX_TWIST};
use bimcraft_core::family::sketch::{self as fs, Targets};
use bimcraft_core::family::views::Which;
use bimcraft_core::family::{DimKind, FamilyDimension, Frame};
use bimcraft_core::geom::{self, P2};
use bimcraft_core::model::TOL;
use bimcraft_core::view3d::Camera;
use rune::TextEdit;

use crate::app::{App, CLICK};
use crate::family::FamilyDoc;
use crate::family::select::{Picked, Pt};
use crate::family::sketch::plane;
use crate::family::sketch::{Drag, Part, REACH, SketchField};
use crate::lang::{t, tf};
use crate::select::Rubber;

fn finite(p: Pt) -> bool {
    p.0.is_finite() && p.1.is_finite()
}

/// What Pick Lines says of a line picked that runs square to the work plane.
fn square_to_plane() -> String {
    t("That runs square to the work plane: it has no line on it to pick.").to_string()
}

fn missed() -> String {
    t("Pick a reference plane, a reference line or a form's edge in the view.").to_string()
}

/// What Pick Lines finds in a plan or an elevation that sees the plane flat: the nearest edge of another form, reference line or
/// reference plane, as seen square on to the plane, within `reach` mm of `raw`.
fn pick_in_view(doc: &FamilyDoc, frame: &Frame, raw: P2, reach: f64) -> Result<Curve, String> {
    let family = doc.family().ok_or_else(|| t("There is no family.").to_string())?;
    let skip = doc.sketch.form.as_ref().and_then(|s| s.index);
    let mut best: Option<(f64, P2, P2)> = None;
    let mut squared = false;
    for (a, b) in family.edges_3d(&doc.sketch_values(), skip) {
        let (p, q) = (frame.local(a).0, frame.local(b).0);
        if p.dist(q) <= TOL {
            squared |= p.dist(raw) <= reach;
            continue;
        }
        let d = geom::dist_to_segment(raw, p, q);
        if d <= reach && best.is_none_or(|(least, ..)| d < least) {
            best = Some((d, p, q));
        }
    }
    match best {
        Some((_, a, b)) => Ok(Curve::line(a, b)),
        None if squared => Err(square_to_plane()),
        None => Err(missed()),
    }
}

/// What Pick Lines finds in {3D}: the edge that shows nearest canvas point `px`, laid square on to the plane.
fn pick_in_3d(doc: &FamilyDoc, cam: &Camera, frame: &Frame, px: Pt) -> Result<Curve, String> {
    let family = doc.family().ok_or_else(|| t("There is no family.").to_string())?;
    let skip = doc.sketch.form.as_ref().and_then(|s| s.index);
    let at = P2(f64::from(px.0), f64::from(px.1));
    let shown = |p: [f64; 3]| {
        let (x, y, _) = cam.project(p);
        (x.is_finite() && y.is_finite()).then_some(P2(x, y))
    };
    let near = family
        .edges_3d(&doc.sketch_values(), skip)
        .into_iter()
        .filter_map(|e| Some((geom::dist_to_segment(at, shown(e.0)?, shown(e.1)?), e)))
        .filter(|(d, _)| *d <= f64::from(REACH))
        .min_by(|a, b| a.0.total_cmp(&b.0));
    let (_, edge) = near.ok_or_else(missed)?;
    let (a, b) = fs::on_plane(frame, edge).map_err(|_| square_to_plane())?;
    Ok(Curve::line(a, b))
}

impl App {
    /// Whether a form is being sketched in the document shown.
    pub fn family_sketching(&self) -> bool {
        self.families.active_doc().is_some_and(|d| d.sketching())
    }

    /// The form selected alone, by its place.
    pub fn family_selected_form(&self) -> Option<usize> {
        match self.families.active_doc()?.selection.only() {
            Some(Picked::Form(i)) => Some(i),
            _ => None,
        }
    }

    /// Create > Extrusion, Blend, Revolve, Sweep or Swept Blend (`kind`), solid or `void`: sketch mode on the work plane, which is the
    /// one Work Plane > Set gave the document where the view shown sees it flat (any plane in {3D}), else the plane the view shown faces.
    pub fn family_create_form(&mut self, kind: FormKind, void: bool) -> bool {
        let Some(doc) = self.families.active_doc_mut() else { return false };
        if doc.sketching() {
            self.message = Some(t("Finish or cancel the sketch first.").to_string());
            return false;
        }
        let shown = (!doc.scene.on).then_some(doc.views.shown);
        let wanted = doc.dialogs.work_plane;
        let host = match doc.family().and_then(|f| f.frame(&wanted).ok()) {
            Some(frame) if shown.is_none_or(|w| plane::flat(w, &frame)) => wanted,
            _ => plane::default_plane(shown),
        };
        match doc.start_sketch(kind, void, host) {
            Ok(()) => {
                self.message = None;
                true
            }
            Err(why) => {
                self.message = Some(why);
                false
            }
        }
    }

    /// Edit Extrusion, Edit Revolve and the others on form `i`: its sketch drawn again, in the view shown if that sees the form's plane
    /// flat, else in {3D}.
    pub fn family_edit_form(&mut self, i: usize) -> bool {
        let Some(doc) = self.families.active_doc_mut() else { return false };
        if doc.sketching() {
            self.message = Some(t("Finish or cancel the sketch first.").to_string());
            return false;
        }
        if let Err(why) = doc.edit_sketch(i) {
            self.message = Some(why);
            return false;
        }
        self.message = None;
        self.sketch_view_follows();
        true
    }

    /// Edit on the form selected alone: false with none.
    pub fn family_edit_selected_form(&mut self) -> bool {
        match self.family_selected_form() {
            Some(i) => self.family_edit_form(i),
            None => false,
        }
    }

    /// A view that does not see the plane being sketched flat gives way to the first that does, else to {3D}.
    fn sketch_view_follows(&mut self) {
        let Some(doc) = self.families.active_doc() else { return };
        let frame = match (doc.sketch.form.as_ref(), doc.family()) {
            (Some(s), Some(f)) => s.frame(f, &doc.sketch_values()),
            _ => None,
        };
        let Some(frame) = frame else { return };
        if doc.scene.on || plane::flat(doc.views.shown, &frame) {
            return;
        }
        match Which::ALL.into_iter().find(|w| plane::flat(*w, &frame)) {
            Some(w) => self.family_show(w),
            None => self.family_show_3d(),
        }
    }

    /// Where a snap or a pick can look, found again when the draft changes. A profile's plane has none of its own: it is not the host's.
    fn family_sketch_targets(&mut self) {
        let Some(doc) = self.families.active_doc_mut() else { return };
        // The key is the model itself and the type previewed: the targets read the type's values, and a kept `Arc` cannot be reused.
        let key = (Arc::clone(doc.model()), doc.preview_type());
        let values = doc.sketch_values();
        let Some(s) = doc.sketch.form.as_ref() else { return };
        if s.targets.as_ref().is_some_and(|k| Arc::ptr_eq(&k.0, &key.0) && k.1 == key.1) {
            return;
        }
        let targets = match (doc.family(), s.part) {
            (Some(f), Part::Main | Part::Top) => f.sketch_targets(&values, &s.host, s.index),
            _ => Targets::default(),
        };
        if let Some(s) = doc.sketch.form.as_mut() {
            s.targets = Some((key.0, key.1, targets));
        }
    }

    /// Canvas point `px` as the sketch sees it: the plane's frame, the point of the plane under it, and how far a click reaches there,
    /// mm. None where nothing is sketched or the view does not see the plane (edge-on, or no picture yet).
    fn sketch_ground(&self, px: Pt) -> Option<(Frame, P2, f64)> {
        if !finite(px) {
            return None;
        }
        let doc = self.families.active_doc()?;
        let frame = doc.sketch.form.as_ref()?.frame(doc.family()?, &doc.sketch_values())?;
        if doc.scene.on {
            let cam = doc.scene.camera()?;
            Some((frame, plane::on_3d(&cam, &frame, px)?, plane::reach_3d(&cam, &frame, px)))
        } else {
            let made = doc.views.current()?;
            Some((frame, plane::on_made(made, &frame, px)?, plane::reach_made(made)))
        }
    }

    /// The pointer is over the canvas at `x`, `y`: where it lands (snapped while a shape is drawn), which the preview and the marker
    /// follow. `shift` keeps a line's step horizontal or vertical.
    pub fn family_sketch_hover(&mut self, x: f32, y: f32, shift: bool) {
        self.family_sketch_targets();
        let snaps = self.snapper.snaps;
        let ground = self.sketch_ground((x, y));
        let Some(s) = self.families.active_doc_mut().and_then(|d| d.sketch.form.as_mut()) else { return };
        match ground {
            Some((_, raw, reach)) => {
                let square = shift && s.tool.is_some_and(Shape::chains) && s.points.len() == 1;
                let found = s.snapping().then(|| s.land(raw, reach, &snaps, square));
                s.hover = found.map(|f| f.at).or(Some(raw));
                s.found = found;
            }
            None => (s.hover, s.found) = (None, None),
        }
    }

    /// The pointer left the canvas.
    pub fn family_sketch_leave(&mut self) {
        if let Some(s) = self.families.active_doc_mut().and_then(|d| d.sketch.form.as_mut()) {
            (s.hover, s.found) = (None, None);
        }
    }

    /// A click at `x`, `y`: the next point of the shape being drawn (snapped), a line picked with Modify, a line picked from the family
    /// with Pick Lines, or with the Dimension tool a line to measure. What goes wrong is said in the strip.
    pub fn family_sketch_click(&mut self, x: f32, y: f32, shift: bool) {
        self.family_sketch_targets();
        let snaps = self.snapper.snaps;
        let Some((frame, raw, reach)) = self.sketch_ground((x, y)) else {
            if self.family_sketching() && x.is_finite() && y.is_finite() {
                self.message = Some(t("The view sees the work plane edge-on: sketch in a view that sees it flat, or in {3D}.").to_string());
            }
            return;
        };
        let Some(doc) = self.families.active_doc_mut() else { return };
        let (three_d, shown) = (doc.scene.on, doc.views.shown);
        // Pick Lines looks in the family, which the sketch is borrowed mutably for below: so it looks first.
        let picking = doc.sketch.form.as_ref().is_some_and(|s| s.tool == Some(Shape::PickLines) && s.dimensioning.is_none());
        let pick: Result<Curve, String> = match (picking, doc.scene.camera()) {
            (false, _) => Err(String::new()),
            (true, Some(cam)) if three_d => pick_in_3d(doc, &cam, &frame, (x, y)),
            (true, _) => pick_in_view(doc, &frame, raw, reach),
        };
        let mut said: Option<String> = None;
        let mut made: Option<FamilyDimension> = None;
        {
            let Some(s) = doc.sketch.form.as_mut() else { return };
            if s.dimensioning.is_some() {
                if three_d {
                    said = Some(t("Dimensions are drawn in a plan or an elevation, not in {3D}.").to_string());
                } else {
                    match s.dimension_click(raw, reach, &frame, shown) {
                        Ok(d) => made = d,
                        Err(why) => said = Some(why),
                    }
                }
            } else {
                let square = shift && s.tool.is_some_and(Shape::chains) && s.points.len() == 1;
                let p = if s.snapping() { s.land(raw, reach, &snaps, square).at } else { raw };
                said = s.click(p, reach, shift, &|| pick.clone());
            }
            s.track();
        }
        if let Some(d) = made
            && let Err(why) = doc.add_sketch_dimension(d)
        {
            said = Some(why);
        }
        self.message = said;
    }

    /// A press at `x`, `y` on the canvas: with Modify, a press on a picked line's end grabs it.
    pub fn family_sketch_grab(&mut self, x: f32, y: f32) {
        let ground = self.sketch_ground((x, y));
        let Some(doc) = self.families.active_doc_mut() else { return };
        doc.views.grab();
        let Some(s) = doc.sketch.form.as_mut() else { return };
        s.grip(None);
        if let (None, Some((_, raw, reach))) = (s.tool, ground)
            && s.dimensioning.is_none()
        {
            let grip = s.lines.grip_at(raw, reach);
            s.grip(grip);
        }
    }

    /// The primary button is dragging from `from` to `to`: a grip follows the pointer, or with Modify a box is dragged out, once it has
    /// travelled past a click.
    pub fn family_sketch_sweep(&mut self, from: Pt, to: Pt) {
        if !finite(from) || !finite(to) {
            return;
        }
        self.family_sketch_hover(to.0, to.1, false);
        let Some(doc) = self.families.active_doc_mut() else { return };
        let boxing = doc.sketch.form.as_ref().is_some_and(|s| s.tool.is_none() && s.dimensioning.is_none() && s.lines.drag.is_none());
        if boxing && (to.0 - from.0).hypot(to.1 - from.1) > CLICK {
            doc.views.rubber = Some(Rubber { from, to });
        }
    }

    /// The press that was dragging was cancelled: the box and the grip go.
    pub fn family_sketch_cancel_drag(&mut self) {
        if let Some(doc) = self.families.active_doc_mut() {
            doc.views.rubber = None;
            if let Some(s) = doc.sketch.form.as_mut() {
                s.grip(None);
            }
        }
    }

    /// A press that began at `from` ended at `to`: a grip let go moves every line end there; a press that hardly moved is a click; a
    /// box takes the lines it holds (left to right) or touches (right to left).
    pub fn family_sketch_release(&mut self, from: Pt, to: Pt, shift: bool) {
        if !finite(from) || !finite(to) {
            return;
        }
        let snaps = self.snapper.snaps;
        let (start, end) = (self.sketch_ground(from), self.sketch_ground(to));
        let travelled = (to.0 - from.0).hypot(to.1 - from.1);
        let Some(doc) = self.families.active_doc_mut() else { return };
        let band = doc.views.rubber.take();
        let grip = doc.sketch.form.as_mut().and_then(|s| s.lines.drag.take());
        if let (Some(Drag::Grip(g)), Some((_, raw, reach))) = (grip, end) {
            if let Some(s) = doc.sketch.form.as_mut() {
                let p = s.land(raw, reach, &snaps, false).at;
                s.lines.move_end(g, p);
                s.track();
            }
            return;
        }
        if travelled <= CLICK {
            self.family_sketch_click(to.0, to.1, shift);
            return;
        }
        if let (Some(_), Some((_, a, _)), Some((_, b, _)), Some(s)) = (band, start, end, doc.sketch.form.as_mut()) {
            let found = s.lines.in_box(a, b, to.0 < from.0);
            if !shift {
                s.lines.picked.clear();
            }
            s.lines.picked.extend(found);
        }
    }

    /// A press in {3D} that began at `from` ended at `to`: a click if it hardly moved and did not turn the camera, which is the sketch's
    /// click on the plane; a drag has turned the camera and draws nothing.
    pub fn family_sketch_click_3d(&mut self, from: Pt, to: Pt, shift: bool) {
        if !finite(from) || !finite(to) || (to.0 - from.0).hypot(to.1 - from.1) > CLICK {
            return;
        }
        let Some(doc) = self.families.active_doc_mut() else { return };
        if std::mem::take(&mut doc.scene.dragged) {
            return;
        }
        self.family_sketch_click(to.0, to.1, shift);
    }

    /// Finish Edit Mode: the form made, as one step of the document's history; or what to fix, the sketch still open.
    pub fn family_finish_sketch(&mut self) -> bool {
        let units = self.session.model.units;
        let Some(doc) = self.families.active_doc_mut() else { return false };
        let done = doc.finish_sketch(units);
        // A part the lines named, put on screen, is in the view that sees it.
        let ok = done.is_ok();
        self.message = done.err();
        if !ok {
            self.sketch_view_follows();
        }
        ok
    }

    /// Cancel Edit Mode: the lines and the dimensions dropped, the draft as it was.
    pub fn family_cancel_sketch(&mut self) {
        if let Some(doc) = self.families.active_doc_mut() {
            doc.cancel_sketch();
            doc.views.rubber = None;
        }
        self.message = None;
    }

    /// Part `p` of the form put on screen (Edit Top, Edit Base, Sketch Path, Edit Profile): refused for a profile while the path does not
    /// chain, saying why.
    pub fn family_sketch_part(&mut self, p: Part) -> bool {
        let Some(s) = self.families.active_doc_mut().and_then(|d| d.sketch.form.as_mut()) else { return false };
        if matches!(p, Part::Profile | Part::End)
            && let Err(why) = s.path()
        {
            self.message = Some(tf("Sketch the path first: {}", &[&why]));
            return false;
        }
        s.set_part(p);
        self.message = None;
        self.sketch_view_follows();
        true
    }

    /// Edit Vertices' Twist: the top's vertices paired with the base's `by` places on (counter-clockwise when positive).
    pub fn family_sketch_twist(&mut self, by: i32) {
        if let Some(s) = self.families.active_doc_mut().and_then(|d| d.sketch.form.as_mut()) {
            s.twist = s.twist.saturating_add(by).clamp(-MAX_TWIST, MAX_TWIST);
        }
    }

    /// The shape picked in the Draw panel (none: Modify), or Axis Line's.
    pub fn family_sketch_tool(&mut self, tool: Option<Shape>, axis: bool) {
        if let Some(s) = self.families.active_doc_mut().and_then(|d| d.sketch.form.as_mut()) {
            s.set_tool(tool, axis);
        }
    }

    /// Pick Path: pick reference planes, reference lines or forms' edges as lines of the path.
    pub fn family_sketch_pick_path(&mut self) {
        if self.family_sketch_part(Part::Main) {
            self.family_sketch_tool(Some(Shape::PickLines), false);
        }
    }

    /// The Dimension tool of `kind`, in a plan or an elevation that sees the sketch's plane flat. Why not, said.
    pub fn family_sketch_dimension(&mut self, kind: DimKind) {
        let Some(doc) = self.families.active_doc() else { return };
        let why = if doc.scene.on {
            Some(t("Dimensions are drawn in a plan or an elevation, not in {3D}.").to_string())
        } else {
            let frame = doc.sketch.form.as_ref().zip(doc.family()).and_then(|(s, f)| s.frame(f, &doc.sketch_values()));
            match frame {
                Some(f) if plane::flat(doc.views.shown, &f) => None,
                _ => Some(t("This view sees the sketch's plane edge-on: dimension it in a view that sees it flat.").to_string()),
            }
        };
        if why.is_some() {
            self.message = why;
            return;
        }
        if let Some(s) = self.families.active_doc_mut().and_then(|d| d.sketch.form.as_mut()) {
            s.set_tool(None, false);
            s.lines.picked.clear();
            s.dimensioning = Some(crate::family::sketch::Dimensioning { kind, first: None });
        }
    }

    /// Chain, on or off, kept for the document.
    pub fn family_sketch_chain(&mut self, on: bool) {
        if let Some(doc) = self.families.active_doc_mut() {
            doc.sketch.chain = on;
            if let Some(s) = doc.sketch.form.as_mut() {
                s.chain = on;
            }
        }
    }

    /// The Radius box of the Options Bar, on or off.
    pub fn family_sketch_radius(&mut self, on: bool) {
        if let Some(s) = self.families.active_doc_mut().and_then(|d| d.sketch.form.as_mut()) {
            s.radius_on = on;
        }
    }

    /// The Depth typed and Enter pressed: End is Start and the depth further, in the project's units. Refused, said, the box shows the
    /// depth the sketch has.
    pub fn family_sketch_depth(&mut self) {
        let units = self.session.model.units;
        let Some(s) = self.families.active_doc_mut().and_then(|d| d.sketch.form.as_mut()) else { return };
        let typed = s.fields.depth.text.clone();
        let done = match units.parse(&typed) {
            Some(d) => s.set_depth(d),
            None => Err(tf("`{}` isn't a length", &[typed.trim()])),
        };
        s.sync_depth();
        self.message = done.err();
    }

    /// The box of the sketch's bars `field` names, for the kit's text input to edit; a scratch one when nothing is sketched.
    pub fn family_sketch_edit(&mut self, field: SketchField) -> &mut TextEdit {
        match self.families.active_doc_mut().and_then(|d| d.sketch.form.as_mut()) {
            Some(s) => match field {
                SketchField::Depth => &mut s.fields.depth,
                SketchField::Sides => &mut s.fields.sides,
                SketchField::Radius => &mut s.fields.radius,
                SketchField::Offset => &mut s.fields.offset,
            },
            None => &mut self.palette.scratch,
        }
    }

    /// Ctrl+Z while sketching: the sketch's own last change taken back (a line drawn, a grip moved, a dimension made).
    pub fn family_sketch_undo(&mut self) -> bool {
        self.families.active_doc_mut().and_then(|d| d.sketch.form.as_mut()).is_some_and(|s| s.undo())
    }

    /// Delete while sketching: the lines picked taken away.
    pub fn family_sketch_delete(&mut self) -> bool {
        let Some(s) = self.families.active_doc_mut().and_then(|d| d.sketch.form.as_mut()) else { return false };
        let any = !s.lines.picked.is_empty();
        s.lines.delete_picked();
        s.track();
        any
    }

    /// Escape while sketching: the shape's points let go, then the tool (Modify). False when it was Modify already.
    pub fn family_sketch_escape(&mut self) -> bool {
        let Some(s) = self.families.active_doc_mut().and_then(|d| d.sketch.form.as_mut()) else { return false };
        let busy = s.tool.is_some() || s.dimensioning.is_some();
        s.escape();
        busy
    }
}

#[cfg(test)]
mod tests;
