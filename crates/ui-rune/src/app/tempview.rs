//! Temporary Hide Element (HH), Hide Category (HC), Isolate Element (HI), Isolate Category (IC), Reset Temporary Hide/Isolate (HR) and
//! Reveal Hidden Elements (RH) as egui's `footer.rs` has them: a view is drawn from a copy of the model with its graphics changed
//! (`tempview.rs`), made once for each model and each setting. The window's, per view: not in the project, saved or undone. A child of
//! `app` so it reaches the private handlers.

use std::sync::Arc;

use bimcraft_core::model::Model;

use super::App;
use crate::lang::t;
use crate::tempview::{Picked, has_graphics};
use crate::views::ViewKind;

impl App {
    /// The model the view shown is drawn from: the project's, but for what the view hides or reveals for now. A setting the project's
    /// view template refuses ends it, and the status bar says why.
    pub(super) fn tempview_model(&mut self) -> Arc<Model> {
        let base = Arc::clone(&self.session.model);
        match self.tempview.model(&base, self.view) {
            Ok(model) => model,
            Err(why) => {
                self.message = Some(why);
                base
            }
        }
    }

    /// Whether the view shown hides, isolates or reveals something for now (the canvas draws Revit's cyan frame round it).
    pub fn tempview_active(&self) -> bool {
        self.tempview.active(self.view)
    }

    /// The view shown is made again from what it now hides: a plan is drawn here, the others asked of their threads.
    fn tempview_redraw(&mut self, clear: bool) {
        if matches!(self.view, ViewKind::Plan(_) | ViewKind::Ceiling(_)) {
            self.redraw();
        }
        if clear {
            self.select(Vec::new());
        } else {
            self.follow_view();
        }
    }

    /// What is selected that the view draws, or why there is nothing to do: said in the status bar.
    fn tempview_picked(&mut self) -> Option<Picked> {
        if !has_graphics(self.view) {
            self.message = Some(t("This view has no graphics to override.").to_string());
            return None;
        }
        let picked = Picked::of(&self.session.model, &self.selection);
        if picked.is_empty() {
            self.message = Some(t("select what to hide or isolate first").to_string());
            return None;
        }
        Some(picked)
    }

    /// HH, or with `category` HC: what is selected, or all of its categories, goes from the view for now. True: it was understood.
    pub fn tempview_hide(&mut self, category: bool) -> bool {
        if let Some(picked) = self.tempview_picked() {
            self.tempview.of(self.view).hide(&picked, category);
            self.tempview_redraw(true);
        }
        true
    }

    /// HI, or with `category` IC: all but what is selected, or all but its categories, goes from the view for now.
    pub fn tempview_isolate(&mut self, category: bool) -> bool {
        if let Some(picked) = self.tempview_picked() {
            let model = Arc::clone(&self.session.model);
            self.tempview.of(self.view).isolate(&model, &picked, category);
            self.tempview_redraw(true);
        }
        true
    }

    /// HR: what the view hid or isolated for now comes back, and Reveal Hidden Elements goes off.
    pub fn tempview_reset(&mut self) -> bool {
        if self.tempview.reset(self.view) {
            self.tempview_redraw(false);
        }
        true
    }

    /// RH: what the view hides for good is drawn in magenta, or hidden again.
    pub fn tempview_reveal(&mut self) -> bool {
        if !has_graphics(self.view) {
            self.message = Some(t("This view has no graphics to override.").to_string());
            return true;
        }
        let temp = self.tempview.of(self.view);
        temp.reveal = !temp.reveal;
        if !temp.active() {
            self.tempview.reset(self.view);
        }
        self.tempview_redraw(false);
        true
    }
}

#[cfg(test)]
#[path = "tempview_tests.rs"]
mod tests;
