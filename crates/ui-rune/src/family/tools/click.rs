//! A click, a press and a drag over the view shown, as the document takes them (slice 6): the tool in hand takes the click (Modify,
//! Reference Plane and Line, Measure, Component, Paste); with none in hand, a press on an element and a drag past a click move the
//! selection, or with Ctrl copy it. Each edit is a family made by `edit.rs` and put in the draft as one step (`edit::put`); a refusal is
//! the words to say, and leaves the draft as it was.

use bimcraft_core::geom::P2;
use bimcraft_core::units::Units;

use super::edit::{self, Refusal};
use super::measure::Measuring;
use super::modify::{self, Click, Next, Tool};
use super::{Hand, MoveDrag, Pressed, Reading, clip, create};
use crate::app::CLICK;
use crate::family::FamilyDoc;
use crate::family::select::{How, Picked, Pt};
use crate::lang::t;

fn finite(p: Pt) -> bool {
    p.0.is_finite() && p.1.is_finite()
}

fn no_view() -> String {
    t("The view isn't made yet: try again in a moment.").to_string()
}

impl FamilyDoc {
    /// What of the selection `items` names the document still holds, in the order selected.
    fn tool_taken(&self, items: &[Picked]) -> Vec<Picked> {
        self.selection.items().iter().copied().filter(|p| items.contains(p)).collect()
    }

    /// `items` moved by `d` (the family's axes), or copies of them put there and selected: one step. Refused, why.
    pub(super) fn tool_apply_shift(&mut self, items: &[Picked], d: [f64; 3], copy: bool) -> Result<(), String> {
        let taken = self.tool_taken(items);
        if taken.is_empty() {
            return Err(t("Nothing selected is shown in this view.").to_string());
        }
        let values = self.tool_values()?;
        let moved = {
            let f = self.family().ok_or_else(|| t("The document has no family.").to_string())?;
            edit::shift(f, &values, &taken, d, copy)?
        };
        edit::put(self, &moved.family)?;
        self.selection.apply(&moved.selected, How::Replace);
        self.tools.seen = self.selection.items().to_vec();
        Ok(())
    }

    /// `items` rotated, mirrored or scaled by `how` (copies of them, with `copy`): one step. Refused, why: the constraints that would break
    /// in the core's words.
    fn tool_apply_transform(
        &mut self,
        items: &[Picked],
        how: bimcraft_core::family::constraints::Transform,
        copy: bool,
    ) -> Result<(), String> {
        let taken = self.tool_taken(items);
        if taken.is_empty() {
            return Err(t("Nothing selected is shown in this view.").to_string());
        }
        let values = self.tool_values()?;
        let moved = {
            let f = self.family().ok_or_else(|| t("The document has no family.").to_string())?;
            edit::transform(f, &values, &taken, how, copy).map_err(Refusal::message)?
        };
        edit::put(self, &moved.family)?;
        self.selection.apply(&moved.selected, How::Replace);
        self.tools.seen = self.selection.items().to_vec();
        Ok(())
    }

    /// A click at canvas point `at` with the tool in hand, `units` the project's: what to say (Measure's reading, a paste's dropped
    /// constraints), or why nothing was done. With no tool in hand it does nothing.
    pub fn tool_click(&mut self, at: Pt, units: Units) -> Result<Option<String>, String> {
        if !finite(at) {
            return Ok(None);
        }
        self.tool_refresh();
        let shift = self.tools.shift;
        let Some(hand) = self.tools.hand.clone() else { return Ok(None) };
        match hand {
            Hand::Modify(tool) => self.tool_modify_click(tool, at, shift, units),
            Hand::Datum { line, first } => self.tool_datum_click(line, first, at, shift),
            Hand::Measure(m) => self.tool_measure_click(m, at, shift, units),
            Hand::Component { family, type_name } => self.tool_component_click(&family, &type_name, at),
            Hand::Paste(p) => self.tool_paste_click(&p, at),
        }
    }

    fn tool_modify_click(&mut self, tool: Tool, at: Pt, shift: bool, units: Units) -> Result<Option<String>, String> {
        let (next, space, shown) = {
            let r = Reading::of(self).ok_or_else(no_view)?;
            let click = Click {
                // Offset reads the side clicked, so its point isn't snapped onto what it offsets.
                q: if matches!(tool, Tool::Offset) { r.mm(at) } else { r.snapped(at) },
                shift,
                axis: if matches!(tool, Tool::Mirror { draw: false, .. }) { r.axis_at(at) } else { None },
                offset: if matches!(tool, Tool::Offset) { r.offset_at(at) } else { None },
                o: &self.tools.options,
                units,
                offset_text: &self.tools.offset.text,
                factor_text: &self.tools.factor.text,
            };
            (modify::click(tool, &click), r.space, r.shown(self.selection.items()))
        };
        match next {
            Next::Tool(now) => self.tools.hand = Some(Hand::Modify(now)),
            Next::Said(why) => return Err(why),
            Next::Shift { d, copy, again } => {
                self.tool_apply_shift(&shown, space.vector(d), copy)?;
                self.tools.hand = again.map(Hand::Modify);
            }
            Next::Rotate { centre, degrees, copy } => {
                self.tool_apply_transform(&shown, space.rotate(centre, degrees), copy)?;
                self.tools.hand = None;
            }
            Next::Mirror { axis, copy } => {
                self.tool_apply_transform(&shown, space.mirror(axis), copy)?;
                self.tools.hand = None;
            }
            Next::Scale { origin, factor } => {
                self.tool_apply_transform(&shown, space.scale(origin, factor), false)?;
                self.tools.hand = None;
            }
            Next::Offset { hit, by, copy } => {
                // Offset takes the one thing clicked, not the selection: it is selected while it goes, and the selection comes back
                // when it is refused.
                let before = self.selection.items().to_vec();
                self.selection.apply(&[hit], How::Replace);
                if let Err(why) = self.tool_apply_shift(&[hit], space.vector(by), copy) {
                    self.selection.apply(&before, How::Replace);
                    return Err(why);
                }
            }
        }
        Ok(None)
    }

    /// Typed in Rotate's Angle box and Enter: the selection turned by `degrees` about the tool's centre. Refused, why.
    pub fn tool_rotate_typed(&mut self, text: &str) -> Result<(), String> {
        self.tool_refresh();
        let Some(Hand::Modify(Tool::Rotate { centre, .. })) = self.tools.hand else {
            return Err(t("Rotate: pick the tool first.").to_string());
        };
        let degrees = text.trim().parse::<f64>().ok().filter(|a| a.is_finite());
        let Some(degrees) = degrees else { return Err(crate::lang::tf("Rotate: `{}` isn't an angle in degrees.", &[text])) };
        let Some(centre) = centre else { return Err(t("Rotate: nothing selected is shown in this view to turn.").to_string()) };
        let (space, shown) = {
            let r = Reading::of(self).ok_or_else(no_view)?;
            (r.space, r.shown(self.selection.items()))
        };
        self.tool_apply_transform(&shown, space.rotate(centre, degrees), self.tools.options.rotate_copy)?;
        self.tools.hand = None;
        Ok(())
    }

    /// Reference Plane's and Reference Line's clicks: the first begins it, the second makes it, selected, and the tool goes on.
    fn tool_datum_click(&mut self, line: bool, first: Option<P2>, at: Pt, shift: bool) -> Result<Option<String>, String> {
        let Some(a) = first else {
            let q = Reading::of(self).ok_or_else(no_view)?.mm(at);
            self.tools.hand = Some(Hand::Datum { line, first: Some(q) });
            return Ok(None);
        };
        self.tools.hand = Some(Hand::Datum { line, first: None });
        let mut f = self.family().cloned().ok_or_else(|| t("The document has no family.").to_string())?;
        let picked = {
            let r = Reading::of(self).ok_or_else(no_view)?;
            let q = r.mm(at);
            let q = if shift { bimcraft_core::snap::orthogonal_step(a, q).0 } else { q };
            if line {
                // On the view's work plane, where the view looks onto it.
                let host = create::work_plane(self.dialogs.work_plane, r.which);
                let frame = f.frame(&host)?;
                create::line(&r.made.staged, r.which, &frame, host, a, q)?.map(|l| {
                    let guid = l.guid;
                    f.lines.push(l);
                    Picked::Line(guid)
                })
            } else {
                create::plane(&r.made.staged, r.which, a, q).map(|p| {
                    let guid = p.guid;
                    f.planes.push(p);
                    Picked::Plane(guid)
                })
            }
        };
        if let Some(p) = picked {
            edit::put(self, &f)?;
            self.selection.apply(&[p], How::Replace);
        }
        Ok(None)
    }

    /// Measure's clicks: the second lays the ruler, which is read; snapped as the Modify tools' points are, Shift keeps it square.
    fn tool_measure_click(&mut self, mut m: Measuring, at: Pt, shift: bool, units: Units) -> Result<Option<String>, String> {
        let (q, which) = {
            let r = Reading::of(self).ok_or_else(no_view)?;
            let q = r.snapped(at);
            let q = match m.first {
                Some(a) if shift => bimcraft_core::snap::orthogonal_step(a, q).0,
                _ => q,
            };
            (q, r.which)
        };
        let said = m.click(q, which, units);
        self.tools.hand = Some(Hand::Measure(m));
        Ok(said)
    }

    /// Component's click: an instance of the nested family and type in hand on the view's work plane, where the click is on it, selected;
    /// the tool is done (Component again places another).
    fn tool_component_click(&mut self, family: &str, type_name: &str, at: Pt) -> Result<Option<String>, String> {
        let mut f = self.family().cloned().ok_or_else(|| t("The document has no family.").to_string())?;
        let made = {
            let r = Reading::of(self).ok_or_else(no_view)?;
            let host = create::work_plane(self.dialogs.work_plane, r.which);
            create::nested_instance(&f, family, type_name, host, r.made.staged.from_view(r.which, r.mm(at)))
        };
        let Some(instance) = made else {
            return Err(t("The view's work plane isn't one of this family's: set another (Work Plane > Set).").to_string());
        };
        f.nested_instances.push(instance);
        edit::put(self, &f)?;
        let last = self.family().map_or(0, |f| f.nested_instances.len().saturating_sub(1));
        self.selection.apply(&[Picked::Nested(last)], How::Replace);
        self.tools.hand = None;
        Ok(None)
    }

    /// A click while a paste follows the pointer: the copies put there, their middle where the click is.
    fn tool_paste_click(&mut self, p: &clip::Pasting, at: Pt) -> Result<Option<String>, String> {
        let values = self.tool_values()?;
        let d = {
            let r = Reading::of(self).ok_or_else(no_view)?;
            let mid = clip::centre(r.family, &r.values, &p.clip, &r.made.staged, r.which).ok_or_else(|| {
                t("Nothing on the clipboard is drawn in this view: paste it in a view that shows it, or Aligned to Same Place.").to_string()
            })?;
            r.space.vector(r.mm(at) - mid)
        };
        let moved = {
            let f = self.family().ok_or_else(|| t("The document has no family.").to_string())?;
            edit::paste(f, &values, &p.clip, Some(d))?
        };
        edit::put(self, &moved.family)?;
        self.selection.apply(&moved.selected, How::Replace);
        self.tools.hand = None;
        Ok(moved.said)
    }

    /// The primary button went down at `at` with no tool in hand: on an element, a drag from here moves the selection. One not selected is
    /// selected first (alone, or added with Ctrl).
    pub fn tool_press(&mut self, at: Pt, how: How) {
        self.tools.pressed = None;
        // A dimension tool's (slice 7) or a pivot's click is its own: no drag of the selection starts under it.
        if self.tools.hand.is_some() || self.dims.tool.is_some() || !finite(at) {
            return;
        }
        let hit = Reading::of(self).and_then(|r| r.made.scene().pick(at));
        let Some(hit) = hit else { return };
        if !self.selection.contains(hit) {
            match how {
                How::Remove => return,
                How::Add | How::Replace => self.selection.apply(&[hit], how),
            }
        }
        self.tools.pressed = Some(Pressed { from: at, hit });
    }

    /// The button is dragging, from where it went down to `to`. True when a tool or a drag takes it (no box is dragged out): the drag
    /// begins once the pointer is past a click's few points of the press, and follows it after.
    pub fn tool_sweep(&mut self, from: Pt, to: Pt) -> bool {
        if self.tools.hand.is_some() {
            return true;
        }
        if let Some(d) = self.tools.moving.as_mut() {
            if finite(to) {
                d.to = to;
            }
            return true;
        }
        let Some(p) = self.tools.pressed else { return false };
        if !finite(from) || !finite(to) || (to.0 - p.from.0).hypot(to.1 - p.from.1) <= CLICK {
            return true;
        }
        let items = Reading::of(self).map(|r| r.shown(self.selection.items())).unwrap_or_default();
        self.tools.pressed = None;
        self.tools.moving = Some(MoveDrag { from: p.from, to, items });
        true
    }

    /// The button came up: the drag it held made, a copy where `copy` (Ctrl as the button comes up decides), else a move. None when no drag
    /// was held; else what came of it (a drag back where it began leaves nothing to save).
    pub fn tool_release(&mut self, copy: bool) -> Option<Result<(), String>> {
        let drag = self.tools.moving.take()?;
        let by = {
            let r = Reading::of(self)?;
            let step = modify::delta(r.mm(drag.from), r.mm(drag.to), self.tools.shift);
            r.space.vector(step)
        };
        if by.iter().all(|v| v.abs() < 1e-9) {
            return Some(Ok(()));
        }
        Some(self.tool_apply_shift(&drag.items, by, copy))
    }
}
