//! Shortcuts run: what a typed code (`WA`, `ZF`, `3D`) or a chord (`Ctrl+0`, `F3`) does in this window. The table is the core's
//! (`shortcuts`), the same egui matches; each entry is done through the methods the buttons use (`set_tool`, `open_command`, `zoom_fit`,
//! `open_view`), so a shortcut and its button cannot differ. An entry this window cannot do yet says so in the status bar, and does
//! nothing else.

use bimcraft_core::engine;
use bimcraft_core::shortcuts::Target;
use serde_json::json;

use super::App;
use crate::discipline::Kind;
use crate::discipline::report::Format;
use crate::keys::{self, Step};
use crate::lang::{t, tf};
use crate::library::{self, Source};
use crate::snapping::Once;
use crate::tools;
use crate::views::ViewKind;

impl App {
    /// A plain letter or digit typed over the window: true when it belongs to a shortcut (it waits for the next letter, or it ran
    /// one), so the window's own keys leave it. With a dialog open the letters are the dialog's.
    pub fn type_key(&mut self, c: char) -> bool {
        if self.dialogs.any() {
            return false;
        }
        match self.letters.push(c, self.now) {
            Step::Waiting => true,
            Step::Run(target) => {
                self.run_target(target);
                true
            }
            Step::Nothing => false,
        }
    }

    /// Drops the letters waiting for a second (Escape): true when there were some.
    pub fn drop_typed(&mut self) -> bool {
        let some = !self.letters.is_empty();
        self.letters.clear();
        some
    }

    /// Drops the letters that have waited too long: true when it did, so the status bar says so.
    pub fn expire_typed(&mut self) -> bool {
        self.letters.expire(self.now)
    }

    /// Seconds until the letters waiting are dropped.
    pub fn typed_in(&self) -> Option<f64> {
        self.letters.due(self.now)
    }

    /// Does what a shortcut names. True when it did; false when this window cannot yet, which the status bar says.
    pub fn run_target(&mut self, target: Target) -> bool {
        match target {
            Target::Command(id) => self.run_shortcut_command(id),
            Target::Desktop(label) => self.run_desktop(label),
        }
    }

    /// Does what a chord's action id names (`cmd.undo`, `ui.view.3d`): the chords that need a file dialog are the window's, in `ui`.
    pub fn run_action(&mut self, action: &str) -> bool {
        match action {
            "ui.find" => {
                self.toggle_find();
                true
            }
            "ui.settings" => {
                self.toggle_settings();
                true
            }
            "ui.view.zoom_fit" => {
                self.zoom_fit();
                true
            }
            "ui.view.3d" => self.run_desktop("3D View"),
            "ui.view.alignment_guides" => self.run_desktop("Alignment Guides"),
            "ui.settings.shortcuts" => self.run_desktop("Keyboard Shortcuts"),
            "ui.view.plan" => {
                if let Some(level) = self.level {
                    self.open_view(ViewKind::Plan(level));
                }
                true
            }
            _ => match action.strip_prefix("cmd.") {
                Some(id) => self.run_shortcut_command(id),
                None => self.unavailable(action),
            },
        }
    }

    /// A command's shortcut: the three that act at once, a tool put in hand, or the command's form.
    fn run_shortcut_command(&mut self, id: &str) -> bool {
        // A dialog of its own, as Find opens it, not the generic form; what stops it opening is said in the status bar.
        if let Some(kind) = Kind::of_command(id) {
            self.open_discipline(kind);
            return true;
        }
        // A library's command (Phasing, Location, Title Blocks, Materials…) opens its manager, as Find's first row does; the generic form
        // stays Find's second row.
        if let Some(info) = library::ALL.iter().find(|i| i.command == id) {
            self.open_library(info.source);
            return true;
        }
        match id {
            "undo" => {
                self.undo();
                true
            }
            "redo" => {
                self.redo();
                true
            }
            "delete" => {
                self.delete_selection();
                true
            }
            // BX turns the 3D view's section box on or off, as the top bar's button does.
            "section_box" => {
                self.orbit_toggle_box();
                true
            }
            // Separate Storeys (SY) takes the stair selected, as Convert to Sketch (TS) does.
            "stair_storeys" => self.on_selected_stair(id, "Separate Storeys"),
            // The group commands take the selection, as the menu's items do, and not a form of ids.
            "create_group" => {
                self.create_group();
                true
            }
            "ungroup" => {
                self.ungroup();
                true
            }
            "edit_group" => {
                self.edit_group();
                true
            }
            "finish_group" => {
                self.finish_group();
                true
            }
            "cancel_group" => {
                self.cancel_group();
                true
            }
            "add_to_group" => {
                self.add_to_group();
                true
            }
            "remove_from_group" => {
                self.remove_from_group();
                true
            }
            "exclude_member" => {
                self.exclude_selected();
                true
            }
            "restore_excluded" => {
                self.restore_excluded();
                true
            }
            _ => {
                if let Some(tool) = tools::id_of(id) {
                    return self.pick_tool(tool);
                }
                if self.open_command(id) {
                    return true;
                }
                let label = engine::find(id).map_or(id, |c| c.label);
                self.unavailable(label)
            }
        }
    }

    /// One of the desktop's own actions, by its English label.
    fn run_desktop(&mut self, label: &str) -> bool {
        match label {
            "3D View" => {
                self.open_named("3d");
                true
            }
            "Modify" if self.boundary.is_some() => {
                self.boundary_tool(None);
                true
            }
            "Modify" => {
                // Back to selecting: the tool, the points it had and Zoom In Region are put down.
                (self.region, self.tool, self.landing) = (false, None, None);
                self.snapper.once = None;
                self.picked.clear();
                self.cut.base = None;
                true
            }
            "Zoom to Fit" => {
                self.zoom_fit();
                true
            }
            "Wireframe" => self.orbit_visual_style(bimcraft_core::graphics::VisualStyle::Wireframe),
            "Hidden Line" => self.orbit_visual_style(bimcraft_core::graphics::VisualStyle::HiddenLine),
            "Shaded" => self.orbit_visual_style(bimcraft_core::graphics::VisualStyle::Shaded),
            "Hide Element" => self.view_hide_selection(false),
            "Hide Category" => self.view_hide_selection(true),
            "Fly Mode" => self.orbit_fly_toggle(),
            "Temporary Hide Element" => self.tempview_hide(false),
            "Temporary Hide Category" => self.tempview_hide(true),
            "Temporary Isolate Element" => self.tempview_isolate(false),
            "Temporary Isolate Category" => self.tempview_isolate(true),
            "Reset Temporary Hide/Isolate" => self.tempview_reset(),
            "Reveal Hidden Elements" => self.tempview_reveal(),
            "Co-Work" => {
                self.cowork_open();
                true
            }
            "Create Similar" => self.create_similar(),
            "Select All Instances" => self.select_instances(),
            // AI shows the Assistant's panel, or hides it.
            "Assistant" => {
                self.toggle_assistant();
                true
            }
            // The managers whose command has another label: the filters, the templates and the classification tables.
            "Filters" => self.manager(Source::ViewFilters),
            "View Templates" => self.manager(Source::ViewTemplates),
            "Classification Manager" => self.manager(Source::Classification),
            "Keyboard Shortcuts" => {
                self.open_report(t(label).to_string(), &keys::listing(), Format::Text);
                true
            }
            // Orthogonal Guides is the same switch as Alignment Guides (F8), as egui has it.
            "Alignment Guides" | "Orthogonal Guides" => {
                self.snapper.snaps.alignment_guides = !self.snapper.snaps.alignment_guides;
                self.reland();
                true
            }
            "Turn Snap Override Off" => {
                self.snapper.once = None;
                self.reland();
                true
            }
            "Convert to Sketch" => self.on_selected_stair("stair_sketch", label),
            _ => {
                // SE, SM, SI, SC, SP, SQ, ST, SN and SO: for the next point.
                if let Some(once) = Once::of_label(label) {
                    self.snapper.once = Some(once);
                    self.reland();
                    return true;
                }
                // A tool of the palette that the table names by its words (PX, PF, LF, AT…).
                if let Some(tool) = tools::id_of_label(label) {
                    return self.pick_tool(tool);
                }
                // The codes no command has the label of, which are a dialog's: PY, RS, CK and UD.
                match Kind::of_desktop(label) {
                    Some(kind) => {
                        self.open_discipline(kind);
                        true
                    }
                    None => self.unavailable(label),
                }
            }
        }
    }

    /// The shortcut picks the tool: typing it again leaves it in hand, as Find does (a button's press may put it down).
    fn pick_tool(&mut self, tool: &'static str) -> bool {
        if self.tool != Some(tool) {
            self.set_tool(tool);
        }
        true
    }

    /// A library manager, by its shortcut.
    fn manager(&mut self, source: Source) -> bool {
        self.open_library(source);
        true
    }

    /// Convert to Sketch (TS) and Separate Storeys (SY): a command of the core on the stair selected, which says what is wrong with
    /// anything else.
    fn on_selected_stair(&mut self, command: &str, what: &str) -> bool {
        let Some(&id) = self.selection.first() else {
            self.message = Some(tf("{}: select a stair", &[t(what)]));
            return false;
        };
        self.run(command, &json!({"id": id}))
    }

    /// Create Similar (CS): the tool that makes what is selected, when the palette has one for its category.
    fn create_similar(&mut self) -> bool {
        let category = match self.selection.as_slice() {
            [id] => self.session.model.elements.get(*id).map(|e| e.category()),
            _ => None,
        };
        match category.and_then(tools::id_of) {
            Some(tool) => self.pick_tool(tool),
            None => {
                self.message = Some(t("Create Similar: select one element that has a tool").to_string());
                false
            }
        }
    }

    /// Select All Instances (SA): the elements of the selected one's category and type.
    fn select_instances(&mut self) -> bool {
        let model = std::sync::Arc::clone(&self.session.model);
        let [id] = self.selection.as_slice() else {
            self.message = Some(t("Select All Instances: select one element").to_string());
            return false;
        };
        let Some(like) = model.elements.get(*id) else { return false };
        let category = like.category();
        let kind = |id| bimcraft_core::element_json(&model, id).get("type").and_then(|v| v.as_str()).map(str::to_string);
        let wanted = kind(*id);
        let ids: Vec<_> =
            model.elements.iter().filter(|(_, e)| e.category() == category).map(|(i, _)| *i).filter(|i| kind(*i) == wanted).collect();
        self.select(ids);
        true
    }

    /// This window cannot do `what` yet: the status bar says so.
    fn unavailable(&mut self, what: &str) -> bool {
        self.message = Some(tf("{}: not in this window yet", &[t(what)]));
        false
    }
}

#[cfg(test)]
mod tests;
