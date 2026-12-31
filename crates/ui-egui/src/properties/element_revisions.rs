//! Properties for project revision clouds and their linked model elements.

use std::collections::{BTreeMap, BTreeSet};

use bimcraft_core::model::{Element, Guid, Id, Model};
use bimcraft_core::revisions::{ElementCloud, Show};
use bimcraft_i18n::msg;
use egui::{ComboBox, Id as UiId, ScrollArea, Ui};
use serde_json::{Value, json};

use super::{composition_act_once, group_header, kind_of_view, length_text, link};
use crate::lang::{t, tf};
use crate::revisions::{element_label, show_name};
use crate::{BimApp, Status};

impl BimApp {
    pub(super) fn element_revisions(&mut self, ui: &mut Ui, model: &Model, ids: &[Id]) {
        let group = msg!("Revisions");
        let open = !self.collapsed.contains(group);
        if group_header(ui, t(group), open) && !self.collapsed.remove(group) {
            self.collapsed.insert(group);
        }
        if !open {
            return;
        }

        let hosts: BTreeSet<Guid> = ids.iter().map(|id| model.guid(*id)).collect();
        let key = UiId::unique(("element-revisions", model.uid, &hosts));
        let current = ui.data(|d| d.get_temp::<Guid>(key));
        let mut occupied = BTreeSet::new();
        let mut common = BTreeMap::new();
        for (id, cloud) in model.project_clouds() {
            let count = cloud.hosts.iter().filter(|g| hosts.contains(*g)).count();
            if count > 0 {
                occupied.insert(cloud.revision);
            }
            if count == hosts.len() {
                common.insert(cloud.revision, (id, cloud));
            }
        }
        let attached: Vec<_> =
            model.revisions.iter().enumerate().filter_map(|(i, r)| common.get(&r.guid).map(|&(id, cloud)| (i, r, id, cloud))).collect();
        let addable: Vec<_> = model.current_revisions().filter(|(_, r)| !r.issued && !occupied.contains(&r.guid)).collect();
        let active = attached.iter().find(|(_, r, _, _)| Some(r.guid) == current).or_else(|| attached.last());
        let numbers = model.revision_numbers();
        let name = |i| element_label(model, &numbers, i);
        let mut pick = None;
        let first = ids[0];
        row(ui, ("element-revision", first), t("Revision"), |ui, label| {
            ui.add_enabled_ui(!attached.is_empty() || !addable.is_empty(), |ui| {
                let shown = active.map_or_else(|| t("None").to_string(), |(i, _, _, _)| name(*i));
                let c = ComboBox::from_id_salt("revision").selected_text(&shown).width(ui.available_width()).truncate().show_ui(ui, |ui| {
                    for &(i, r, _, _) in &attached {
                        if ui.selectable_label(active.is_some_and(|(_, a, _, _)| a.guid == r.guid), name(i)).clicked() {
                            pick = Some((r, true));
                        }
                    }
                    if !addable.is_empty() {
                        if !attached.is_empty() {
                            ui.separator();
                        }
                        ui.label(t(if ids.len() == 1 { msg!("Add Revision") } else { msg!("Create Cloud for Selection") }));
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
                || composition_act_once(ui.ctx(), "element-revision", first)
                    && self.run("revision_cloud", json!({"hosts": ids, "revision": r.id})).is_some())
        {
            ui.data_mut(|d| d.insert_temp(key, r.guid));
        }
        let mut change = None;
        if let Some(&(_, r, id, cloud)) = active {
            if r.issued {
                ui.label(t("Issued"));
            }
            ui.add_enabled_ui(!r.issued, |ui| {
                change = display(ui, model, id, cloud).map(|p| (id, p));
            });
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button(t("Revisions…")).clicked() {
                self.open_revisions();
            }
            if let Some(&(_, r, id, _)) = active {
                if ui.button(t(msg!("Select Cloud"))).clicked() {
                    self.selection = vec![id];
                }
                if ui
                    .add_enabled(!r.issued, egui::Button::new(t("Remove")))
                    .on_hover_text(t(msg!("Remove this cloud from all its linked elements")))
                    .clicked()
                {
                    change = Some((id, json!({"remove": true})));
                }
            }
        });
        if let Some((id, mut params)) = change
            && composition_act_once(ui.ctx(), "element-revision", first)
        {
            params["id"] = json!(id);
            self.run("revision_cloud", params);
        }
        ui.add_space(6.0);
    }

    /// Replaces the cloud's links with the other selected elements. Returns whether the command changed the selection.
    pub(super) fn link_selected_cloud(&mut self, ui: &mut Ui, model: &Model, group_scope: Option<&bimcraft_core::groups::Scope>) -> bool {
        if self.selection.len() < 2 {
            return false;
        }
        let mut clouds = self.selection.iter().filter_map(|&id| model.project_cloud(id).map(|cloud| (id, cloud)));
        let Some((id, cloud)) = clouds.next() else { return false };
        if clouds.next().is_some() {
            return false;
        }
        let hosts: Vec<_> = self.selection.iter().copied().filter(|host| *host != id).collect();
        if !hosts.iter().all(|host| model.can_revise_element(*host)) {
            return false;
        }

        let locked = if model.is_pinned(id) {
            Some(msg!("Unpin the cloud to change its linked elements."))
        } else if model.revision(cloud.revision).is_some_and(|(_, r)| r.issued) {
            Some(msg!("The cloud's revision is issued."))
        } else {
            None
        };
        let group_editable = bimcraft_core::groups::held(model, &[id], group_scope).is_none();
        let response = ui
            .add_enabled(group_editable && locked.is_none(), egui::Button::new(t(msg!("Link Selected Elements"))))
            .on_hover_text(t(msg!("Replace the cloud's linked elements with the current selection.")));
        let response = match locked {
            Some(why) => response.on_disabled_hover_text(t(why)),
            None => response,
        };
        if response.clicked()
            && composition_act_once(ui.ctx(), "link-selected-cloud", id)
            && self.run("revision_cloud", json!({"id": id, "hosts": hosts})).is_some()
        {
            self.selection = vec![id];
            return true;
        }
        ui.add_space(4.0);
        false
    }

    pub(super) fn project_cloud_properties(&mut self, ui: &mut Ui, model: &Model, id: Id, cloud: &ElementCloud) {
        let revision = model.revision(cloud.revision).map(|(_, r)| r);
        let issued = revision.is_some_and(|r| r.issued);
        if issued {
            ui.label(t("Issued"));
        }

        let mut changes = serde_json::Map::new();
        let mut error = None;
        ui.add_enabled_ui(!issued, |ui| {
            row(ui, ("cloud-revision", id), t("Revision"), |ui, label| {
                if let Some(to) = crate::revisions::combo(ui, (id, "revision"), label, model, Some(cloud.revision)) {
                    changes.insert("revision".into(), to);
                }
            });
            for (key, caption, value) in [("mark", "Mark", &cloud.mark), ("comments", "Comments", &cloud.comments)] {
                row(ui, (id, key), t(caption), |ui, label| {
                    if let Some(typed) = self.field(ui, id, key, value.clone(), label, "") {
                        changes.insert(key.into(), json!(typed));
                    }
                });
            }
            if let Some(Value::Object(display)) = display(ui, model, id, cloud) {
                changes.extend(display);
            }
        });

        if let Some(r) = revision.filter(|r| !r.date.is_empty()) {
            row(ui, (id, "revision-date"), t("Date"), |ui, _| {
                ui.label(&r.date);
            });
        }

        ui.add_space(6.0);
        ui.label(t(msg!("Linked Elements")));
        let hosts: Vec<Id> = cloud.hosts.iter().filter_map(|g| model.elements.id(*g)).collect();
        ui.indent(("cloud-links", id), |ui| {
            for host in &hosts {
                if link(ui, model, *host) {
                    self.selection = vec![*host];
                }
            }
        });
        let fixed = issued || model.is_pinned(id);
        ui.add_enabled_ui(!fixed, |ui| {
            let current = hosts.iter().map(Id::to_string).collect::<Vec<_>>().join(", ");
            row(ui, (id, "hosts"), t(msg!("Host IDs")), |ui, label| {
                if let Some(typed) = self.field(ui, id, "hosts", current, label, t(msg!("Comma-separated IDs"))) {
                    match typed.split(',').map(|s| s.trim().parse::<Id>()).collect::<Result<Vec<_>, _>>() {
                        Ok(hosts) => {
                            changes.insert("hosts".into(), json!(hosts));
                        }
                        Err(_) => {
                            error = Some(t(msg!("Enter element IDs separated by commas. Use Detach Cloud to clear the links.")).into())
                        }
                    }
                }
            });
        });

        if let Some(mut region) = cloud.region {
            ui.add_space(6.0);
            ui.label(t(msg!("Cloud Bounds")));
            let fields = [
                [("min-x", msg!("Min X")), ("min-y", msg!("Min Y")), ("min-z", msg!("Min Z"))],
                [("max-x", msg!("Max X")), ("max-y", msg!("Max Y")), ("max-z", msg!("Max Z"))],
            ];
            let mut changed = false;
            for (corner, fields) in region.iter_mut().zip(fields) {
                for (coord, (key, caption)) in corner.iter_mut().zip(fields) {
                    row(ui, (id, key), t(caption), |ui, label| {
                        let current = length_text(model, *coord, self.show_units);
                        if fixed {
                            ui.label(current);
                        } else if let Some(typed) = self.field(ui, id, key, current, label, "") {
                            if let Some(mm) = model.units.parse(&typed).filter(|mm| mm.is_finite()) {
                                *coord = mm;
                                changed = true;
                            } else {
                                error = Some(tf("`{}` is not a length", &[typed.trim()]));
                            }
                        }
                    });
                }
            }
            if changed {
                changes.insert("region".into(), json!(region));
            }
        }
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if ui.button(t("Revisions…")).clicked() {
                self.open_revisions();
            }
            if !hosts.is_empty() && ui.add_enabled(!fixed, egui::Button::new(t(msg!("Detach Cloud")))).clicked() {
                changes.remove("hosts");
                changes.insert("detach".into(), json!(true));
            }
        });
        if let Some(text) = error {
            self.status = Status { text, error: true, folders: Vec::new() };
        } else if !changes.is_empty() && composition_act_once(ui.ctx(), "project-cloud", id) {
            changes.insert("id".into(), json!(id));
            self.run("revision_cloud", Value::Object(changes));
        }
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
