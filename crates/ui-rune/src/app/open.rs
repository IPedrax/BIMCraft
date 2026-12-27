//! Showing another view. What comes with a view is dropped (the pointer, the box, the points a tool had picked, the camera's
//! history, the frame); what belongs to the model stays, and the selection is the model's, not a view's, so opening any view
//! keeps it, as egui's `open_sheet` does.

use bimcraft_core::ids::Id;

use super::App;
use crate::camera::{Camera, MAX_SCALE, MIN_SCALE};
use crate::views::{self, ViewKind};

impl App {
    /// Shows `kind`, framed. False when it is already on screen or the model has no such view, and nothing changes.
    pub fn open_view(&mut self, kind: ViewKind) -> bool {
        if kind == self.view || !views::exists(&self.session.model, kind) {
            return false;
        }
        self.leave();
        self.close_menu();
        (self.fitted, self.moved) = (false, false);
        (self.rubber, self.region, self.moving) = (None, false, None);
        self.history.clear();
        self.picked.clear();
        self.forget_typed();
        self.view = kind;
        // A paste waiting for its click and a tool in hand follow the pointer in a plan only.
        if !crate::clip::by_hand(kind) {
            (self.pasting, self.tool) = (None, None);
            self.sync_bar();
        }
        if let Some(level) = views::level_of(&self.session.model, kind) {
            self.level = Some(level);
        }
        self.settle();
        true
    }

    /// Shows `level`'s plan and frames `extent` (`[[x, y], [x, y]]`, mm) with some room round it. A plan already on
    /// screen is not opened again: only its camera moves to the extent.
    pub fn show_plan_extent(&mut self, level: Id, extent: [[f64; 2]; 2]) {
        let [[x0, y0], [x1, y1]] = extent;
        if ![x0, y0, x1, y1].iter().all(|v| v.is_finite()) {
            return;
        }
        if self.view != ViewKind::Plan(level) && !self.open_view(ViewKind::Plan(level)) {
            return;
        }
        // The core's inquiry extent is in model millimetres; as egui's `canvas.show`, a 2 m square fills the canvas at
        // most, and 70% of the canvas is the framed extent, leaving room round it.
        let (w, h) = (f64::from(self.size.0.max(1.0)), f64::from(self.size.1.max(1.0)));
        let (dx, dy) = ((x1 - x0).abs().max(2000.0), (y1 - y0).abs().max(2000.0));
        let scale = (0.7 * (w / dx).min(h / dy)).clamp(MIN_SCALE, MAX_SCALE);
        let limit = bimcraft_core::model::MAX_COORD;
        let cx = ((x0 + x1) / 2.0).clamp(-limit, limit);
        let cy = ((y0 + y1) / 2.0).clamp(-limit, limit);
        if !(scale.is_finite() && cx.is_finite() && cy.is_finite()) {
            return;
        }
        self.remember();
        self.zoom_goal = None;
        self.camera = Camera { cx, cy, scale, angle: self.camera.angle };
        self.moved = true;
        self.fitted = true;
        self.redraw();
    }

    /// What belonged to the project that was replaced goes: the framing, the history, the points picked, the selection, a paste waiting for its
    /// click, the digits typed for a point, what the views hid for now (ids begin again at 100000 in every project), the Assistant's chat
    /// (a reply on its way must not act on the new project) and Co-Work's session.
    pub(super) fn forget_old_project(&mut self) {
        self.mark_saved();
        self.autosave_replaced();
        self.assistant_project_replaced();
        // A dialog about the old project's elements would act on another project's at the same ids: it closes, and one out working is not put back.
        (self.dialogs.discipline, self.discipline_stale) = (None, true);
        (self.fitted, self.moved) = (false, false);
        self.history.clear();
        self.picked.clear();
        self.selection.clear();
        self.pasting = None;
        self.forget_typed();
        self.tempview = Default::default();
        self.cowork_replaced();
    }

    /// Opens the first view of a kind by its short name (`section`, `elevation`, `sheet`, `schedule`, `ceiling`, `3d`): what the
    /// measurement starts a window on (`BIMCRAFT_RUNE_VIEW`). False for another name, or a project with none of that kind.
    pub fn open_named(&mut self, name: &str) -> bool {
        let first = |group: &str| self.views.groups.iter().find(|g| g.label == group).and_then(|g| g.entries.first()).map(|e| e.kind);
        let kind = match name {
            "3d" => Some(ViewKind::View3D(None)),
            "section" => first("Sections (Building Section)"),
            "elevation" => first("Elevations (Building Elevation)"),
            "sheet" => first("Sheets (all)"),
            "schedule" => first("Schedules/Quantities (all)"),
            "ceiling" => first("Ceiling Plans"),
            _ => None,
        };
        kind.is_some_and(|k| self.open_view(k))
    }

    /// After the model, the selection or the view may have changed: what the view shown is made of is made again (the section's
    /// picture is asked for, the schedule's grid is built), and what another kind of view held is let go.
    pub(super) fn follow_view(&mut self) {
        self.ask_section();
        self.ask_paper();
        self.ask_orbit();
        self.make_grid();
    }
}

#[cfg(test)]
mod tests;
