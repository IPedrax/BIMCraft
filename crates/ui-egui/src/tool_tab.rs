//! What a placing tool adds to its green tab, after the Modify tab's own panels: a door's, a window's and a column's Load Family
//! and Tag on Placement. (A reference plane's, a grid's and a separation line's Draw panel is `draw.rs`'s `datum_panel`; the
//! dimension kinds are the Annotate tab's own panel.)

use bimcraft_core::graphics::{self, Group};
use bimcraft_i18n::msg;
use egui::Ui;
use serde_json::json;

use crate::lang::t;
use crate::{BimApp, Icon, Sheet, Tool, big_button, ribbon};

impl BimApp {
    /// The kind of tag the tool in hand ticks with Tag on Placement: a door's, a window's, a column's.
    fn placed_kind(&self) -> Option<&'static str> {
        match self.tool {
            Tool::Door => Some("door"),
            Tool::Window => Some("window"),
            Tool::Column => Some("column"),
            _ => None,
        }
    }

    /// Whether the tool in hand has [`Self::placing_panels`].
    pub(crate) fn placing_tool(&self) -> bool {
        self.placed_kind().is_some()
    }

    /// A door's, a window's or a column's own panels: a family brought in from a file, and whether the plan tags each as it is
    /// placed (the plan's Tag as You Draw, this kind's tick).
    pub(crate) fn placing_panels(&mut self, ui: &mut Ui) {
        let Some(kind) = self.placed_kind() else { return };
        ribbon::kept(ui, msg!("Mode"), |ui| {
            let tip = msg!("Load Family: a family saved as a .bimf file (or an earlier .json), BIMCraft's own");
            if big_button(ui, Icon::LoadFamily, "Load Family", false, tip).clicked() {
                let dialog = rfd::AsyncFileDialog::new().add_filter(t("BIMCraft family"), &bimcraft_core::files::FAMILIES);
                self.ask_file(ui.ctx(), dialog, false, |app, path| app.load_family_file(&path));
            }
        });
        ribbon::kept(ui, msg!("Tag"), |ui| {
            let view = match self.sheet {
                Sheet::Plan(id) | Sheet::Ceiling(id) => Some(id),
                _ => None,
            };
            let m = &self.session.model;
            let own = view.and_then(|v| graphics::graphics_of(m, v));
            let locked = own.and_then(|g| g.controlled_by(m, Group::Tags)).map(crate::graphics::controlled_note);
            let on = view.and_then(|v| bimcraft_core::tag_drawn::ticks_of(m, v)).is_some_and(|ticks| ticks.contains_key(kind));
            let mut ticks = own.map(|g| g.tag_new.clone()).unwrap_or_default();
            let tip = msg!("Tag on Placement: this plan tags each one as it is placed (its Tag as You Draw)");
            // Ticked with no tag type to take, it would tag nothing.
            let can = view.is_some() && locked.is_none() && (on || m.tag_defaults.contains_key(kind));
            let why = match locked {
                Some(note) => note,
                None if view.is_none() => t("Tags are placed as you draw in a plan.").to_string(),
                None => t("There's no tag type for these yet: make one in Tag Types.").to_string(),
            };
            let r = ui.add_enabled_ui(can, |ui| big_button(ui, Icon::Tag, "Tag on Placement", on, tip)).inner;
            if r.on_disabled_hover_text(why).clicked()
                && let Some(view) = view
            {
                if on {
                    ticks.remove(kind);
                } else {
                    ticks.insert(kind.to_string(), None);
                }
                self.run("graphics", json!({"view": view, "tag_new": ticks}));
            }
        });
    }
}
