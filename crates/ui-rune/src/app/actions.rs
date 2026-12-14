//! The ribbon's tabs of buttons that do something where a tool would be held: open a dialog (Reinforce, Detail, the quantities), run a command on the
//! selection (Frame, Remove Framing) or open a command's form (Create Circuit, Panel Schedule, Load IEC 60617 Symbols). They are egui's Structure panels
//! Reinforcement, Quantities and Framing and its Electrical panels, as two tabs after the tools'; the ribbon draws them as it draws a plugin's tabs
//! (`plugin_tabs`), a button's id being `action:<id>`. A child of `app` so it reaches the private fields.

use bimcraft_core::ids::Id;
use bimcraft_core::model::Element;
use bimcraft_plugin::{RibbonCommand, RibbonPanel, RibbonTab};
use serde_json::json;

use super::App;
use crate::discipline::Kind;
use crate::lang::{t, tf};

/// An action: its id and its English label, which `lang::t` translates.
type Action = (&'static str, &'static str);
/// A group of an action tab: its English name and its actions.
type Group = (&'static str, &'static [Action]);

/// (tab, groups): what the two tabs hold.
const ACTION_TABS: &[(&str, &[Group])] = &[
    (
        "Reinforcement",
        &[
            ("Reinforcement", &[("reinforce", "Reinforce"), ("rebar_detail", "Detail")]),
            ("Quantities", &[("materials", "Materials"), ("steel_list", "Steel List"), ("cut_plan", "Cut Plan")]),
            ("Framing", &[("frame", "Frame"), ("unframe", "Remove Framing")]),
        ],
    ),
    (
        "Circuits",
        &[
            ("Electrical", &[("circuit", "Create Circuit"), ("panel_schedule", "Panel Schedule")]),
            ("Symbols", &[("symbol_set", "Load IEC 60617 Symbols")]),
        ],
    ),
];

/// The tabs, as the ribbon draws them: a button's id is `action:<id>`.
pub(super) fn tabs() -> Vec<RibbonTab> {
    ACTION_TABS
        .iter()
        .map(|(tab, groups)| RibbonTab {
            name: Some(t(tab).to_string()),
            panels: groups
                .iter()
                .map(|(group, buttons)| RibbonPanel {
                    name: t(group).to_string(),
                    commands: buttons
                        .iter()
                        .enumerate()
                        .map(|(order, (id, label))| RibbonCommand {
                            id: format!("action:{id}"),
                            label: t(label).to_string(),
                            order: order as i64,
                        })
                        .collect(),
                })
                .collect(),
        })
        .collect()
}

impl App {
    /// What a button of an action tab does, by its id: a dialog opens, Frame and Remove Framing work on the selection, and the rest open their command's form.
    pub fn press_action(&mut self, id: &str) -> bool {
        match id {
            "reinforce" => self.open_discipline(Kind::Reinforce),
            "rebar_detail" => self.open_discipline(Kind::RebarDetail),
            "materials" => self.open_discipline(Kind::Materials),
            "steel_list" => self.open_discipline(Kind::SteelList),
            "cut_plan" => self.open_discipline(Kind::CutPlan),
            "frame" => self.frame_selection(true),
            "unframe" => self.frame_selection(false),
            other => self.open_command(other),
        }
    }

    /// Frame (or Remove Framing): the selected walls, floors and roofs framed (or framed no more), as one step. Why not, in the status bar.
    fn frame_selection(&mut self, frame: bool) -> bool {
        let m = &self.session.model;
        let hosts: Vec<Id> = self
            .selection
            .iter()
            .copied()
            .filter(|id| matches!(m.elements.get(*id), Some(Element::Wall(_) | Element::Floor(_) | Element::Roof(_))))
            .collect();
        if hosts.is_empty() {
            self.message = Some(t("Select the walls, floors or roofs to frame first.").to_string());
            return false;
        }
        match self.execute(if frame { "frame" } else { "unframe" }, &json!({"ids": hosts})) {
            Ok(done) => {
                let n = hosts.len().to_string();
                let members = done["members"].as_u64().unwrap_or(0).to_string();
                let ty = done["type"].as_str().unwrap_or_default();
                let mut said = if frame { tf("{} framed as {}: {} members.", &[&n, ty, &members]) } else { tf("{} unframed.", &[&n]) };
                // What could not be framed as the type says is the core's own words.
                if let Some(first) = done["warnings"].as_array().into_iter().flatten().filter_map(|w| w.as_str()).next() {
                    said = format!("{said} {first}");
                }
                self.message = Some(said);
                true
            }
            Err(why) => {
                self.message = Some(why);
                false
            }
        }
    }
}

#[cfg(test)]
#[path = "actions_tests.rs"]
mod tests;
