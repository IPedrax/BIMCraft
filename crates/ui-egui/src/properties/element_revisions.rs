//! Revision attachments in a model element's Properties.

use std::collections::{BTreeMap, BTreeSet};

use bimcraft_core::model::{Element, Guid, Id, Model};
use bimcraft_core::revisions::{ElementCloud, Show};
use bimcraft_i18n::msg;
use egui::{ComboBox, Id as UiId, ScrollArea, Ui};
use serde_json::{Value, json};

use super::{composition_act_once, group_header, kind_of_view};
use crate::BimApp;
use crate::lang::t;
use crate::revisions::{element_label, show_name};

impl BimApp {
    pub(super) fn element_revisions(&mut self, ui: &mut Ui, model: &Model, id: Id) {
        let group = msg!("Revisions");
        let open = !self.collapsed.contains(group);
        if group_header(ui, t(group), open) && !self.collapsed.remove(group) {
            self.collapsed.insert(group);
        }
        if !open {
            return;
        }

        let element = model.guid(id);
        let key = UiId::unique(("element-revision", model.uid, element));
        let current = ui.data(|d| d.get_temp::<Guid>(key));
        let (attached, addable): (Vec<_>, Vec<_>) = model
            .current_revisions()
            .filter(|(_, r)| !r.issued || r.elements.contains_key(&element))
            .partition(|(_, r)| r.elements.contains_key(&element));
        let active = attached.iter().find(|(_, r)| Some(r.guid) == current).or_else(|| attached.last());
        let numbers = model.revision_numbers();
        let name = |i| element_label(model, &numbers, i);
        let mut pick = None;
        row(ui, ("element-revision", id), t("Revision"), |ui, label| {
            ui.add_enabled_ui(!attached.is_empty() || !addable.is_empty(), |ui| {
                let shown = active.map_or_else(|| t("None").to_string(), |(i, _)| name(*i));
                let c = ComboBox::from_id_salt("revision").selected_text(&shown).width(ui.available_width()).truncate().show_ui(ui, |ui| {
                    for &(i, r) in &attached {
                        if ui.selectable_label(active.is_some_and(|(_, a)| a.guid == r.guid), name(i)).clicked() {
                            pick = Some((r, true));
                        }
                    }
                    if !addable.is_empty() {
                        if !attached.is_empty() {
                            ui.separator();
                        }
                        ui.label(t("Add Revision"));
                        for &(i, r) in &addable {
                            if ui.selectable_label(false, name(i)).clicked() {
                                pick = Some((r, false));
                            }
                        }
                    }
                });
                c.response.labelled_by(label).on_hover_text(shown);
            });
        });
        if let Some((r, attached)) = pick
            && (attached
                || composition_act_once(ui.ctx(), "element-revision", id)
                    && self.run("element_revision", json!({"id": id, "revision": r.id})).is_some())
        {
            ui.data_mut(|d| d.insert_temp(key, r.guid));
        }
        let mut change = None;
        if let Some((_, r)) = active
            && let Some(cloud) = r.elements.get(&element)
        {
            if r.issued {
                ui.label(t("Issued"));
            }
            ui.add_enabled_ui(!r.issued, |ui| {
                change = display(ui, model, id, cloud).map(|p| (r.id, p));
            });
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button(t("Revisions…")).clicked() {
                self.open_revisions();
            }
            if let Some((_, r)) = active
                && ui.add_enabled(!r.issued, egui::Button::new(t("Remove"))).clicked()
            {
                change = Some((r.id, json!({"remove": true})));
            }
        });
        if let Some((revision, mut params)) = change
            && composition_act_once(ui.ctx(), "element-revision", id)
        {
            params["id"] = json!(id);
            params["revision"] = json!(revision);
            self.run("element_revision", params);
        }
        ui.add_space(6.0);
    }
}

/// Give the description more room than a half-width property value. Long translated labels wrap.
fn row(ui: &mut Ui, salt: impl egui::AsIdSalt, caption: &str, field: impl FnOnce(&mut Ui, UiId)) {
    ui.push_id(salt, |ui| {
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            let width = (ui.available_width() - ui.spacing().scroll.bar_width).max(0.0);
            ui.set_max_width(width);
            let size = [width * 0.30, ui.spacing().interact_size.y];
            let label = ui.add_sized(size, egui::Label::new(caption).wrap().halign(egui::Align::Min));
            field(ui, label.id);
        });
    });
}

fn display(ui: &mut Ui, model: &Model, id: Id, cloud: &ElementCloud) -> Option<Value> {
    let mut show = cloud.show;
    row(ui, ("element-revision-show", id), t("Show as"), |ui, label| {
        let c = ComboBox::from_id_salt("show").selected_text(t(show_name(show))).width(ui.available_width()).truncate().show_ui(ui, |ui| {
            for (_, option) in Show::ALL {
                ui.selectable_value(&mut show, option, t(show_name(option)));
            }
        });
        c.response.labelled_by(label).on_hover_text(t(show_name(show)));
    });
    let mut change = (show != cloud.show).then(|| json!({"show": show}));
    ui.indent(("element-revision-views", id), |ui| {
        let all = cloud.views.is_none();
        if ui.radio(all, t("All visible views")).clicked() && !all {
            change = Some(json!({"views": null}));
        }
        if ui.radio(!all, t("Only these views")).clicked() && all {
            change = Some(json!({"views": model.revision_views()}));
        }
        if let Some(views) = &cloud.views
            && let Some(checked) = view_checkboxes(ui, model, views)
        {
            change = Some(json!({"views": checked}));
        }
    });
    change
}

fn view_checkboxes(ui: &mut Ui, model: &Model, views: &BTreeSet<Guid>) -> Option<Vec<Id>> {
    let mut sheets: BTreeMap<Guid, BTreeSet<&str>> = BTreeMap::new();
    for id in model.rare("viewport") {
        if let Some(Element::Viewport(vp)) = model.elements.get(id)
            && let Some(sheet) = model.sheet(vp.sheet)
        {
            let view = model.revision_view_key(vp.view);
            sheets.entry(view).or_default().insert(&sheet.number);
        }
    }
    let mut change = None;
    let height = 6.0 * ui.spacing().interact_size.y;
    ScrollArea::vertical().min_scrolled_height(height).max_height(height).auto_shrink([false, true]).show(ui, |ui| {
        for id in model.revision_views() {
            let guid = model.revision_view_key(model.guid(id));
            let Some(name) = model.view_name(id) else { continue };
            let kind = match model.elements.get(id) {
                Some(Element::PlanView(v)) if v.ceiling => msg!("Ceiling Plan"),
                Some(Element::PlanView(v)) if v.area_set.is_some() => msg!("Area Plan"),
                Some(Element::View3D(_)) => msg!("3D View"),
                _ => kind_of_view(model, id),
            };
            let mut label = format!("{}: {name}", t(kind));
            if let Some(numbers) = sheets.get(&guid) {
                let numbers: Vec<_> = numbers.iter().copied().collect();
                label.push_str(&format!(" ({})", numbers.join(", ")));
            }
            let mut checked = views.contains(&guid);
            if ui.checkbox(&mut checked, label).changed() {
                change =
                    Some(views.iter().filter(|&&g| g != guid).filter_map(|g| model.elements.id(*g)).chain(checked.then_some(id)).collect());
            }
        }
    });
    change
}
