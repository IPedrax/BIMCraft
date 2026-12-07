//! Showing another view. What comes with a view is dropped (the pointer, the box, the points a tool had picked, the camera's
//! history, the frame); what belongs to the model stays, and the selection is the model's, not a view's, so opening any view
//! keeps it, as egui's `open_sheet` does.

use super::App;
use crate::lang::t;
use crate::views::{self, ViewKind};

impl App {
    /// Shows `kind`, framed. False when it is already on screen or the model has no such view, and nothing changes.
    pub fn open_view(&mut self, kind: ViewKind) -> bool {
        if kind == self.view || !views::exists(&self.session.model, kind) {
            return false;
        }
        // A sketch belongs to its plan.
        if self.boundary.as_ref().is_some_and(|b| b.view != kind) {
            self.message = Some(t("Finish or cancel the sketch before leaving its plan.").to_string());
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

    /// What belonged to the project that was replaced goes: the framing, the history, the points picked, the selection, a paste waiting for its
    /// click, the digits typed for a point, what the views hid for now (ids begin again at 100000 in every project), the Assistant's chat
    /// (a reply on its way must not act on the new project) and Co-Work's session.
    pub(super) fn forget_old_project(&mut self) {
        self.mark_saved();
        self.autosave_replaced();
        self.assistant_project_replaced();
        // A dialog about the old project's elements would act on another project's at the same ids: it closes, and one out working is not put back.
        (self.dialogs.discipline, self.discipline_stale) = (None, true);
        // A sketch of the old project's goes with its tool.
        if self.boundary.take().is_some() {
            self.tool = None;
        }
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
