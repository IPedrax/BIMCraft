//! The Irrigation tab: the Irrigation Pipe tool (IP) and its Options Bar's Follow Ground and Depth, which lay a pipe under the
//! toposolid it is drawn over ([irrigation](../../../../docs/areas/irrigation.md#the-desktop)).

use bimcraft_core::codes::Discipline;
use bimcraft_core::model::Model;
use bimcraft_i18n::msg;
use egui::{TextEdit, Ui};

use crate::lang::{t, tf};
use crate::{BimApp, Icon, Tool, panel};

/// The Irrigation Pipe tool's Options Bar: whether a pipe follows the ground, and how deep its top lies, as typed.
pub(crate) struct IrrigationOptions {
    pub(crate) follow: bool,
    pub(crate) depth: String,
}

impl Default for IrrigationOptions {
    fn default() -> Self {
        IrrigationOptions { follow: true, depth: "300".into() }
    }
}

impl BimApp {
    /// The Irrigation tab: its pipes, and the segments and systems they are of, the plumbing code's sections.
    pub(crate) fn irrigation_tab(&mut self, ui: &mut Ui) {
        self.tools(ui, "Select", &[(Icon::Modify, "Modify", "Modify (MD): select elements", Tool::Modify)]);
        panel(ui, msg!("Pipes"), |ui| {
            let pipe = (
                Icon::Pipe,
                "Irrigation Pipe",
                msg!(
                    "Irrigation Pipe (IP): click its start and its end; a chain of clicks makes a pipe for each step. With Follow Ground on, it lies under the toposolid it is drawn over, as deep as the Options Bar says"
                ),
                Tool::Run(bimcraft_core::irrigation::PIPE, None),
            );
            self.buttons(ui, &[pipe]);
            let tip = msg!(
                "Irrigation Settings: the drip lines, and the pipe segments and systems, in the plumbing code of Manage > Building Codes"
            );
            self.settings_button(
                ui,
                Icon::Pipe,
                "Irrigation Settings",
                tip,
                Discipline::Plumbing,
                &["drip_lines", "pipe_segments", "pipe_systems"],
            );
            self.show_disconnects_button(ui);
        });
    }

    /// The Irrigation Pipe tool's own part of the Options Bar.
    pub(crate) fn irrigation_options(&mut self, ui: &mut Ui) {
        ui.checkbox(&mut self.site.irrigation.follow, t("Follow Ground"));
        let hint = self.session.model.units.name();
        ui.add_enabled_ui(self.site.irrigation.follow, |ui| {
            let l = ui.label(t("Depth:"));
            ui.add(TextEdit::singleline(&mut self.site.irrigation.depth).desired_width(56.0).hint_text(hint)).labelled_by(l.id);
        });
    }

    /// How deep under the ground the Options Bar lays an irrigation pipe, mm; none with Follow Ground off. An error where the box
    /// can't be read.
    pub(crate) fn irrigation_depth(&self, m: &Model) -> Result<Option<f64>, String> {
        if !self.site.irrigation.follow {
            return Ok(None);
        }
        let text = self.site.irrigation.depth.trim();
        m.units.parse(text).map(Some).ok_or_else(|| tf("irrigation pipe: `{}` is not a depth", &[text]))
    }
}
