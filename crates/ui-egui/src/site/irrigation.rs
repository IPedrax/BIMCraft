//! The Irrigation tab: the Irrigation Pipe tool (IP) and its Options Bar's Follow Ground and Depth, which lay a pipe under the
//! toposolid it is drawn over, and the Sprinkler tool (SK), the Component tool placing a head with the Radius, Arc and Start
//! Angle of its Options Bar ([irrigation](../../../../docs/areas/irrigation.md#the-desktop)).

use bimcraft_core::codes::Discipline;
use bimcraft_core::family::Category;
use bimcraft_core::graphics::graphics_of;
use bimcraft_core::irrigation::{head, symbol};
use bimcraft_core::model::Model;
use bimcraft_i18n::msg;
use egui::{TextEdit, Ui};
use serde_json::{Value, json};

use crate::lang::{t, tf};
use crate::{BimApp, Icon, Status, Tool, big_button, panel, ribbon};

/// The Irrigation Pipe tool's Options Bar: whether a pipe follows the ground, and how deep its top lies, as typed.
pub(crate) struct IrrigationOptions {
    pub(crate) follow: bool,
    pub(crate) depth: String,
    /// A new sprinkler's throw (blank: its type's greatest), arc and where the arc starts, as typed.
    pub(crate) radius: String,
    pub(crate) arc: String,
    pub(crate) start: String,
}

impl Default for IrrigationOptions {
    fn default() -> Self {
        IrrigationOptions { follow: true, depth: "300".into(), radius: String::new(), arc: String::new(), start: String::new() }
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
                "Irrigation Settings: the drip lines, the sprinkler heads and their symbols, and the pipe segments and systems, in the plumbing code of Manage > Building Codes"
            );
            self.settings_button(
                ui,
                Icon::Pipe,
                "Irrigation Settings",
                tip,
                Discipline::Plumbing,
                &["drip_lines", "sprinkler_heads", "irrigation_symbols", "pipe_segments", "pipe_systems"],
            );
            self.show_disconnects_button(ui);
        });
        panel(ui, msg!("Sprinklers"), |ui| {
            self.sprinkler_button(ui);
            self.coverage_button(ui);
        });
    }

    /// The Sprinkler tool, and under it every sprinkler type of the project to place.
    fn sprinkler_button(&mut self, ui: &mut Ui) {
        let tip = msg!(
            "Sprinkler (SK): a head placed where you click, standing on the toposolid or the floor there. Radius, Arc and Start Angle on the Options Bar say what it waters"
        );
        let on = self.placing_sprinkler();
        let r = big_button(ui, Icon::Sprinkler, "Sprinkler", on, tip);
        let mut picked = None;
        ribbon::choices(ui, &r, false, |ui| {
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                for (family, ty) in self.sprinkler_types() {
                    if ui.button(format!("{family}: {ty}")).clicked() {
                        picked = Some((family, ty));
                    }
                }
            });
        });
        if let Some((family, ty)) = picked {
            self.place_sprinkler(family, ty);
        }
    }

    /// Show Coverage: the hatch over what each sprinkler wets, on or off in the view on screen.
    fn coverage_button(&mut self, ui: &mut Ui) {
        let tip = msg!("Show Coverage: hatches what each sprinkler waters in this view, so the ground left dry shows");
        let view = self.annotation_view();
        let on = view
            .and_then(|v| graphics_of(&self.session.model, v))
            .is_some_and(|g| !g.resolved(&self.session.model).hides(symbol::COVERAGE));
        let r = ui.add_enabled_ui(view.is_some(), |ui| big_button(ui, Icon::PlantingArea, "Show Coverage", on, tip)).inner;
        if r.on_disabled_hover_text(t("Open a plan first")).clicked()
            && let Some(view) = view
        {
            self.run("graphics", json!({"view": view, if on { "hide" } else { "show" }: [symbol::COVERAGE]}));
        }
    }

    /// The project's sprinkler types, by family.
    fn sprinkler_types(&self) -> Vec<(String, String)> {
        let heads = self.session.model.families.iter().filter(|(_, f)| f.category == Category::IrrigationSprinkler);
        heads.flat_map(|(n, f)| f.types.keys().map(move |ty| (n.clone(), ty.clone()))).collect()
    }

    /// Whether what the Component tool places is a sprinkler.
    pub(crate) fn placing_sprinkler(&self) -> bool {
        self.tool == Tool::Component && self.placing().is_some_and(|(f, _)| self.session.model.families.get(&f).is_some_and(head::throws))
    }

    fn place_sprinkler(&mut self, family: String, ty: String) {
        self.set_tool(Tool::Component);
        self.component = Some((family, ty));
    }

    /// The Sprinkler tool: the head placed last, else the one the `sprinkler` command takes unasked.
    pub(crate) fn start_sprinkler(&mut self) {
        let m = &self.session.model;
        let last = self.component.clone().filter(|(f, ty)| m.families.get(f).is_some_and(|f| head::throws(f) && f.types.contains_key(ty)));
        match last.or_else(|| bimcraft_core::irrigation::commands::usual(m)) {
            Some((family, ty)) => self.place_sprinkler(family, ty),
            None => {
                self.status =
                    Status { text: t("The project has no sprinkler family: load one first.").into(), error: true, folders: Vec::new() };
            }
        }
    }

    /// The Options Bar while a sprinkler is placed: its type, and what it waters.
    pub(crate) fn sprinkler_options(&mut self, ui: &mut Ui) {
        let Some(now) = self.placing() else { return };
        let l = ui.label(t("Sprinkler:"));
        let mut picked = None;
        let r =
            egui::ComboBox::from_id_salt("sprinkler-type").selected_text(format!("{}: {}", now.0, now.1)).width(220.0).show_ui(ui, |ui| {
                for (f, ty) in self.sprinkler_types() {
                    if ui.selectable_label((&f, &ty) == (&now.0, &now.1), format!("{f}: {ty}")).clicked() {
                        picked = Some((f, ty));
                    }
                }
            });
        r.response.labelled_by(l.id);
        let units = self.session.model.units;
        let most = self.session.model.families.get(&now.0).and_then(|f| f.types.get(&now.1)?.get(head::MAX_RADIUS)?.as_f64());
        if let Some(picked) = picked {
            self.component = Some(picked);
        }
        let o = &mut self.site.irrigation;
        let l = ui.label(t("Radius:"));
        ui.add(TextEdit::singleline(&mut o.radius).desired_width(56.0).hint_text(most.map_or(String::new(), |r| units.length(r))))
            .labelled_by(l.id)
            .on_hover_text(t("How far it throws. Blank is as far as its type can"));
        let l = ui.label(t("Arc:"));
        ui.add(TextEdit::singleline(&mut o.arc).desired_width(40.0).hint_text("360°"))
            .labelled_by(l.id)
            .on_hover_text(t("The part of the circle it waters, in degrees. Blank is all of it"));
        let l = ui.label(t("Start Angle:"));
        ui.add(TextEdit::singleline(&mut o.start).desired_width(40.0).hint_text("0°"))
            .labelled_by(l.id)
            .on_hover_text(t("Where its arc starts, in degrees counter-clockwise from east; the arc goes on counter-clockwise"));
    }

    /// `component`'s `params` as `sprinkler`'s, with what the Options Bar says, the ghost's turn added to its Start Angle.
    /// None, with the status saying so, where a box can't be read.
    pub(crate) fn sprinkler_params(&mut self, params: Value) -> Option<Value> {
        let o = &self.site.irrigation;
        let degrees = |text: &str| text.trim().trim_end_matches('°').trim().replace(',', ".").parse::<f64>().ok().filter(|a| a.is_finite());
        let mut out = json!({"family": params["family"], "type": params["type"], "at": params["at"]});
        for key in ["level", "host"] {
            if let Some(v) = params.get(key) {
                out[key] = v.clone();
            }
        }
        let read = [
            ("radius", msg!("Radius: `{}` is not a length"), &o.radius, self.session.model.units.parse(o.radius.trim())),
            ("arc", msg!("Arc: `{}` is not an angle in degrees"), &o.arc, degrees(&o.arc)),
            ("start_angle", msg!("Start Angle: `{}` is not an angle in degrees"), &o.start, degrees(&o.start)),
        ];
        for (key, wrong, text, value) in read {
            match value {
                _ if text.trim().is_empty() => {}
                Some(x) => out[key] = json!(x),
                None => {
                    self.status = Status { text: tf(wrong, &[text.trim()]), error: true, folders: Vec::new() };
                    return None;
                }
            }
        }
        let turn = params["angle"].as_f64().unwrap_or(0.0);
        if turn != 0.0 {
            out["start_angle"] = json!((out["start_angle"].as_f64().unwrap_or(0.0) + turn).rem_euclid(360.0));
        }
        Some(out)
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
