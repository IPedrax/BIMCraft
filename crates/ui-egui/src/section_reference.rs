//! Reference sections: the Section tool's option to make one, a mark that opens another section, and the Reference group of
//! a section's properties, which turns a section that is a view into one and back.

use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Id, Model};
use egui::{ComboBox, Ui};
use serde_json::{Value, json};

use crate::lang::{t, tf};
use crate::properties::{grid, group_header};
use crate::{BimApp, Status};

/// The sections a reference section may open, those that are views, by name; `except` left out.
fn sections(m: &Model, except: Option<Id>) -> Vec<(Id, String)> {
    let mut found: Vec<(Id, String)> =
        m.rare("section").into_iter().filter(|id| Some(*id) != except).filter_map(|id| Some((id, m.section(id)?.name.clone()))).collect();
    found.sort_by(|a, b| a.1.cmp(&b.1));
    found
}

/// The section picked among `sections`, `now` shown: the one clicked. The list is `width` wide, or fills its column.
fn picker(ui: &mut Ui, salt: &str, label: &str, sections: &[(Id, String)], now: Option<Id>, width: Option<f32>) -> Option<Id> {
    let l = ui.label(label);
    let shown = sections.iter().find(|(id, _)| Some(*id) == now).map_or("", |(_, name)| name.as_str());
    let (width, mut picked) = (width.unwrap_or(ui.available_width()), None);
    let r = ComboBox::from_id_salt(salt).selected_text(shown).width(width).truncate().show_ui(ui, |ui| {
        for (id, name) in sections {
            if ui.selectable_label(Some(*id) == now, name).clicked() {
                picked = Some(*id);
            }
        }
    });
    r.response.labelled_by(l.id);
    picked
}

impl BimApp {
    /// The Section tool's Options Bar: whether the line drawn is a reference section, and the section it opens.
    pub(crate) fn section_options(&mut self, ui: &mut Ui) {
        ui.checkbox(&mut self.drawing.section_reference, t("Reference another section"));
        if !self.drawing.section_reference {
            return;
        }
        let sections = sections(&self.session.model, None);
        if sections.is_empty() {
            ui.label(t("No sections yet: draw the one to refer to first."));
            return;
        }
        if !sections.iter().any(|(id, _)| Some(*id) == self.drawing.section_target) {
            self.drawing.section_target = sections.first().map(|(id, _)| *id);
        }
        if let Some(id) = picker(ui, "section-target", t("Section:"), &sections, self.drawing.section_target, Some(180.0)) {
            self.drawing.section_target = Some(id);
        }
    }

    /// The section from `a` to `b`, of the type the Type Selector names: a view of its own, or with the Options Bar's reference on,
    /// a mark that opens the section picked there.
    pub(crate) fn make_section(&mut self, a: P2, b: P2) {
        let mut params = json!({"start": [a.0, a.1], "end": [b.0, b.1]});
        let m = &self.session.model;
        if let Some(name) = self.types.get("section").filter(|n| m.section_types.contains_key(*n)) {
            params["type"] = json!(name);
        }
        if self.drawing.section_reference {
            let Some(target) = self.drawing.section_target.filter(|id| m.section(*id).is_some()) else {
                self.status =
                    Status { text: t("Pick the section the reference section refers to").into(), error: true, folders: Vec::new() };
                return;
            };
            params["target"] = json!(target);
        }
        if let Some(made) = self.run("section", params)
            && self.drawing.section_reference
        {
            let name = made["name"].as_str().unwrap_or_default().to_string();
            self.status = Status {
                text: tf("Reference section made: its mark opens `{}`; double-click it to go there", &[&name]),
                error: false,
                folders: Vec::new(),
            };
        }
    }

    /// A section's Reference group in Properties: a view of its own, or a mark that opens another section, whose number, name and
    /// sheet its head prints.
    pub(crate) fn section_reference(&mut self, ui: &mut Ui, model: &Model, id: Id) {
        // Of a mark picked, not of the view on screen, which would go from under the cursor.
        if self.selection != [id] {
            return;
        }
        let Some(Element::Section(v)) = model.elements.get(id) else { return };
        let sections = sections(model, Some(id));
        let target = v.target.and_then(|t| model.elements.id(t));
        let group = "Reference";
        let open = !self.collapsed.contains(group);
        if group_header(ui, t(group), open) && !self.collapsed.remove(group) {
            self.collapsed.insert(group);
        }
        if !open {
            return;
        }
        let mut set: Option<Value> = None;
        let mut missing = false;
        grid(ui, ("properties", id, group), |ui| {
            let label = ui.label(t("Shows:"));
            let now = if target.is_some() { t("Another Section") } else { t("Its Own View") };
            let r = ComboBox::from_id_salt("section-source").selected_text(now).width(ui.available_width()).truncate().show_ui(ui, |ui| {
                if ui.selectable_label(target.is_none(), t("Its Own View")).clicked() && target.is_some() {
                    set = Some(Value::Null);
                }
                if ui.selectable_label(target.is_some(), t("Another Section")).clicked() && target.is_none() {
                    // No other section to open: say so, and leave this one as it is.
                    match sections.first() {
                        Some((first, _)) => set = Some(json!(first)),
                        None => missing = true,
                    }
                }
            });
            r.response.labelled_by(label.id);
            ui.end_row();
            if target.is_some() {
                if let Some(picked) = picker(ui, "section-refers-to", t("Section:"), &sections, target, None) {
                    set = Some(json!(picked));
                }
                ui.end_row();
            }
        });
        if missing {
            self.status =
                Status { text: t("There is no other section to refer to: draw it first.").into(), error: true, folders: Vec::new() };
        }
        if let Some(target) = set {
            self.run("modify", json!({"id": id, "target": target}));
        }
    }
}
