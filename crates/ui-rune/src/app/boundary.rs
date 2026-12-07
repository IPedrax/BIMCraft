//! The project's sketch mode in the app: Boundary Line and Edit Boundary, what the pointer does over the plan while sketching (snap, a
//! click, a grip dragged, a box), Finish and Cancel Edit Mode, the Draw panel's tools, and the keys, which are the sketch's while it
//! is open. What the lines are for and what Finish asks of the core is `crate::boundary`'s. A child of `app`, so it reaches the
//! private handlers.

use std::sync::Arc;

use bimcraft_core::draw::{self, Shape};
use bimcraft_core::geom::P2;
use bimcraft_core::model::Element;
use bimcraft_core::sketch::SketchLine;
use bimcraft_core::snap::Kind;
use rune::TextEdit;
use serde_json::json;

use super::{App, CLICK};
use crate::boundary::{self, Boundary, Of};
use crate::family::sketch::{Drag, REACH, SketchField};
use crate::lang::t;
use crate::select::{How, Rubber};
use crate::snapping::Landing;

impl App {
    /// Whether the plan on screen can take a sketch: says so when it cannot.
    fn sketch_plan(&mut self) -> bool {
        let there = crate::clip::by_hand(self.view) && self.level.is_some();
        if !there {
            self.message = Some(t("Sketch in a floor plan or a ceiling plan: open one.").to_string());
        }
        there
    }

    /// Boundary Line of a new element of `tool` (`floor`, `floor_structural`, `ceiling`, `roof`, `shaft`) in the plan on screen.
    pub fn start_boundary(&mut self, tool: &'static str) -> bool {
        if self.boundary.is_some() || !self.sketch_plan() {
            return false;
        }
        self.tool = Some(tool);
        self.open_boundary(Of::New(tool), Vec::new(), matches!(tool, "floor" | "floor_structural"));
        true
    }

    /// Whether Edit Boundary can redraw what is selected: one floor, ceiling, shaft or footprint roof, in a plan, with nothing in hand.
    pub fn can_edit_boundary(&self) -> bool {
        self.boundary.is_none()
            && self.tool.is_none()
            && crate::clip::by_hand(self.view)
            && matches!(self.selection.as_slice(), [id] if boundary::editable(&self.session.model, *id))
    }

    /// Edit Boundary: the outline and holes of the element selected as lines to edit, those it kept with their ids.
    pub fn edit_boundary(&mut self) -> bool {
        let (true, &[id]) = (self.can_edit_boundary(), self.selection.as_slice()) else { return false };
        // A floor or a ceiling that follows a room has the room's outline.
        if self.session.model.finish_of(id).is_some() {
            self.message = Some(t("Its outline is its room's: disconnect it in Properties to sketch it").to_string());
            return false;
        }
        let kept = self.exec("edit_boundary", &json!({"id": id}));
        match kept.and_then(|r| serde_json::from_value::<Vec<SketchLine>>(r["sketch"].clone()).map_err(|e| e.to_string())) {
            Ok(lines) => {
                let floor = matches!(self.session.model.elements.get(id), Some(Element::Floor(_)));
                self.open_boundary(Of::Edit(id), lines, floor);
                true
            }
            Err(why) => {
                self.message = Some(why);
                false
            }
        }
    }

    fn open_boundary(&mut self, of: Of, lines: Vec<SketchLine>, core: bool) {
        self.close_menu();
        self.picked.clear();
        (self.rubber, self.region, self.moving, self.pasting, self.message) = (None, false, None, None, None);
        self.selection.clear();
        self.boundary = Some(Boundary::new(of, self.view, lines, core, self.session.model.units));
        self.refresh();
        self.reland();
    }

    /// Sketch mode off, with nothing in hand.
    fn close_boundary(&mut self) -> Option<Boundary> {
        let was = self.boundary.take()?;
        (self.tool, self.rubber, self.landing) = (None, None, None);
        self.reland();
        Some(was)
    }

    /// Cancel Edit Mode: the lines dropped and the model as it was; the element that was being edited is selected again.
    pub fn cancel_boundary(&mut self) {
        let Some(was) = self.close_boundary() else { return };
        self.message = None;
        if let Of::Edit(id) = was.of
            && self.session.model.elements.get(id).is_some()
        {
            self.select(vec![id]);
        }
    }

    /// Finish Edit Mode: what the lines are for is made, as one undo step, and selected; or what is wrong is said, the lines it is
    /// about marked, and the sketch stays open.
    pub fn finish_boundary(&mut self) -> bool {
        // What is typed in the Options Bar, which a new element reads.
        self.bar_store();
        let (Some(b), Some(level)) = (&self.boundary, self.level) else { return false };
        let of = b.of;
        let commands = match boundary::finish(&self.session.model, level, of, &b.draft.lines.lines, &self.bar.settings) {
            Ok(commands) => commands,
            Err((why, wrong)) => {
                if let Some(b) = &mut self.boundary {
                    b.draft.lines.wrong = wrong;
                }
                self.message = Some(why);
                return false;
            }
        };
        // The core may still refuse what the lines make (a shaft with no height): its words are the message.
        let Some(made) = self.run_commands(&commands) else { return false };
        let ids = match of {
            Of::Edit(id) => vec![id],
            Of::New(_) => made.iter().filter_map(|v| v["id"].as_u64()).collect(),
        };
        self.close_boundary();
        self.select(ids);
        true
    }

    /// The model point under canvas point `px`, and how far a click reaches there, mm.
    fn boundary_ground(&self, px: (f32, f32)) -> Option<(P2, f64)> {
        let view = self.camera.view(self.size.0, self.size.1);
        let p = view.mm(px);
        (px.0.is_finite() && px.1.is_finite() && p.is_finite() && view.scale > 0.0).then(|| (p, f64::from(REACH) / view.scale))
    }

    /// Where a point drawn at `px` lands: on the sketch's own lines where a loop closes (their ends) and where the plan has nothing,
    /// else as a point of the plan does.
    fn boundary_snap(&mut self, px: (f32, f32), from: &[P2]) -> Option<Landing> {
        let (raw, reach) = self.boundary_ground(px)?;
        let (b, level) = (self.boundary.as_ref()?, self.level?);
        let square = self.square && b.draft.tool.is_some_and(Shape::chains) && from.len() == 1;
        let own = b.draft.land(raw, reach, &self.snapper.now(), square);
        let view = self.camera.view(self.size.0, self.size.1);
        let plan = self.snapper.land(&self.session.model, level, &view, px, from, square)?;
        let nothing = plan.guides.is_empty() && plan.found.kind == Kind::Free;
        let mine = own.kind == Kind::Endpoint || (nothing && !matches!(own.kind, Kind::Free | Kind::Angle));
        Some(if mine { Landing { found: own, guides: Vec::new(), at: own.at } } else { plan })
    }

    /// The pointer as the sketch sees it: snapped while a shape is drawn or a line's end dragged, as it is for Modify and the picks.
    pub(super) fn boundary_land(&mut self) {
        self.landing = None;
        let at = self.cursor;
        let raw = at.and_then(|px| self.boundary_ground(px)).map(|g| g.0);
        let Some(b) = &mut self.boundary else { return };
        (b.draft.hover, b.draft.found) = (raw, None);
        if !b.draft.snapping() || b.draft.tool == Some(Shape::PickFaces) {
            return;
        }
        let from = if b.draft.lines.drag.is_some() { Vec::new() } else { b.draft.points.clone() };
        self.landing = at.and_then(|px| self.boundary_snap(px, &from));
        if let (Some(l), Some(b)) = (&self.landing, &mut self.boundary) {
            b.draft.hover = Some(l.at);
        }
    }

    /// A press on the plan while sketching: with Modify, a press on a picked line's end takes it.
    pub fn boundary_press(&mut self, x: f32, y: f32) {
        let ground = self.boundary_ground((x, y));
        let Some(b) = &mut self.boundary else { return };
        b.draft.grip(None);
        if let (None, Some((p, reach))) = (b.draft.tool, ground) {
            let grip = b.draft.lines.grip_at(p, reach);
            b.draft.grip(grip);
        }
    }

    /// The primary button dragging while sketching: a grip follows the pointer, Modify drags out a box, and a drawing tool pans.
    pub(super) fn boundary_sweep(&mut self, from: (f32, f32), to: (f32, f32)) {
        let Some(b) = &self.boundary else { return };
        let (drawing, gripped) = (b.draft.tool.is_some(), b.draft.lines.drag.is_some());
        let travelled = (to.0 - from.0).hypot(to.1 - from.1) > CLICK;
        if drawing {
            if travelled {
                self.drag(to.0 - from.0, to.1 - from.1);
            }
        } else if gripped {
            self.cursor = Some(to);
            self.boundary_land();
        } else if travelled {
            self.rubber = Some(Rubber { from, to });
        }
    }

    /// The press while sketching let go: a grip moves every line end there, a press that hardly moved is a click, and a box takes the
    /// lines it holds (left to right) or touches (right to left).
    pub(super) fn boundary_release(&mut self, from: (f32, f32), to: (f32, f32), how: How) {
        let band = self.rubber.take();
        if ![from.0, from.1, to.0, to.1].iter().all(|v| v.is_finite()) {
            return;
        }
        self.settle_view();
        self.cursor = Some(to);
        let clicked = (to.0 - from.0).hypot(to.1 - from.1) <= CLICK;
        let grip = self.boundary.as_ref().and_then(|b| b.draft.lines.drag);
        let target = match grip {
            Some(_) if !clicked => self.boundary_snap(to, &[]).map(|l| l.at),
            _ => None,
        };
        let (a, z) = (self.boundary_ground(from), self.boundary_ground(to));
        if let Some(b) = &mut self.boundary {
            b.draft.grip(None);
        }
        if clicked {
            return self.boundary_click(to.0, to.1, how != How::Replace);
        }
        let Some(b) = &mut self.boundary else { return };
        if let (Some(Drag::Grip(g)), Some(p)) = (grip, target) {
            b.draft.lines.move_end(g, p);
        } else if let (Some(_), Some((a, _)), Some((z, _))) = (band, a, z) {
            let found = b.draft.lines.in_box(a, z, to.0 < from.0);
            if how == How::Replace {
                b.draft.lines.picked.clear();
            }
            b.draft.lines.picked.extend(found);
        }
        b.draft.track();
        self.reland();
    }

    /// A click while sketching: the next point of the shape (snapped), a line picked with Modify, or a line picked off the plan.
    fn boundary_click(&mut self, x: f32, y: f32, shift: bool) {
        // What lies under the pointer is found afresh, as a hover finds it.
        self.cursor = None;
        self.hover(x, y);
        let Some((raw, reach)) = self.boundary_ground((x, y)) else { return };
        let m = Arc::clone(&self.session.model);
        let at = self.landing.as_ref().map_or(raw, |l| l.at);
        let Some(b) = &mut self.boundary else { return };
        let said = match b.draft.tool {
            Some(Shape::PickFaces) => {
                let wall = self.under.iter().copied().find(|id| m.wall(*id).is_some());
                (!wall.is_some_and(|id| b.pick_wall(&m, id, raw))).then(|| t("Pick Walls: click a wall.").to_string())
            }
            tool => {
                let line = self.under.iter().find_map(|id| draw::element_curve(&m, *id));
                let pick = || line.clone().ok_or_else(|| t("Pick Lines: click a wall, a grid or a line.").to_string());
                let p = if matches!(tool, None | Some(Shape::PickLines)) { raw } else { at };
                b.draft.click(p, reach, shift, &pick)
            }
        };
        b.draft.track();
        self.message = said;
        self.reland();
    }

    /// The Draw panel's shape (none: Modify), Pick Lines, or Pick Walls (`Shape::PickFaces`).
    pub fn boundary_tool(&mut self, tool: Option<Shape>) {
        if let Some(b) = &mut self.boundary {
            b.draft.set_tool(tool, false);
        }
        self.reland();
    }

    /// Walls' Outline: the outline of the plan's walls put in the sketch, to edit before Finish.
    pub fn boundary_walls_outline(&mut self) {
        let (Some(b), Some(level)) = (&mut self.boundary, self.level) else { return };
        let offset = b.draft.options().offset;
        match boundary::walls_outline(&self.session.model, level, b.of == Of::New("roof"), offset) {
            Ok(lines) => {
                let copy = !b.put(lines);
                b.draft.track();
                self.message = copy.then(|| t("This outline is already in the sketch: the same outline is not drawn twice.").to_string());
            }
            Err(why) => self.message = Some(why),
        }
    }

    /// Pick Walls on the core's face (Extend into wall), or on the finish.
    pub fn boundary_core(&mut self, on: bool) {
        if let Some(b) = &mut self.boundary {
            b.core = on;
        }
    }

    pub fn boundary_chain(&mut self, on: bool) {
        if let Some(b) = &mut self.boundary {
            b.draft.chain = on;
        }
    }

    pub fn boundary_radius(&mut self, on: bool) {
        if let Some(b) = &mut self.boundary {
            b.draft.radius_on = on;
        }
    }

    /// The box of the sketch's bar `field` names, for the kit's text input to edit; a scratch one when nothing is sketched.
    pub fn boundary_field(&mut self, field: SketchField) -> &mut TextEdit {
        match &mut self.boundary {
            Some(b) => match field {
                SketchField::Depth => &mut b.draft.fields.depth,
                SketchField::Sides => &mut b.draft.fields.sides,
                SketchField::Radius => &mut b.draft.fields.radius,
                SketchField::Offset => &mut b.draft.fields.offset,
            },
            None => &mut self.palette.scratch,
        }
    }

    /// Delete while sketching: the lines picked taken away.
    pub(super) fn boundary_delete(&mut self) -> bool {
        let Some(b) = &mut self.boundary else { return false };
        let any = !b.draft.lines.picked.is_empty();
        b.draft.lines.delete_picked();
        b.draft.track();
        any
    }

    /// Ctrl+Z while sketching: the sketch's own last change taken back.
    pub(super) fn boundary_undo(&mut self) -> bool {
        let undone = self.boundary.as_mut().is_some_and(|b| b.draft.undo());
        self.reland();
        undone
    }

    /// Escape while sketching: the shape's points let go, then the tool (Modify). False when there was neither.
    pub(super) fn boundary_escape(&mut self) -> bool {
        let Some(b) = &mut self.boundary else { return false };
        let busy = b.draft.tool.is_some() || !b.draft.points.is_empty();
        b.draft.escape();
        self.reland();
        busy
    }

    /// Enter while sketching: the chain being drawn ends.
    pub(super) fn boundary_end_chain(&mut self) -> bool {
        let Some(b) = &mut self.boundary else { return false };
        let any = !b.draft.points.is_empty();
        b.draft.points.clear();
        self.reland();
        any
    }

    /// Backspace while sketching: the last point clicked of the shape is given back.
    pub(super) fn boundary_back_point(&mut self) -> bool {
        let Some(b) = &mut self.boundary else { return false };
        let any = b.draft.points.pop().is_some();
        self.reland();
        any
    }
}

#[cfg(test)]
#[path = "boundary_tests.rs"]
mod tests;
