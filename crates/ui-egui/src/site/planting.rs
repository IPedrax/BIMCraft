//! Planting in the window ([planting](../../../../docs/areas/planting.md)): Site > Planting's Place Plant (a plant type
//! of the project, or one picked in the Plant Database, placed as a component with its Age or Planted Height from the
//! Options Bar) and Planting Area (a boundary sketched and planted with the plant being placed). Each runs a command.

use bimcraft_core::family::Category;
use bimcraft_core::model::{Element, Id};
use bimcraft_core::plants::generic;
use bimcraft_i18n::msg;
use egui::{RichText, TextEdit, Ui};
use serde_json::{Value, json};

use crate::lang::{t, tf};
use crate::sketch::Of;
use crate::style::pal;
use crate::{BimApp, Icon, Status, Tool, ribbon};

/// What a new plant or planting area takes from the Options Bar, as typed.
#[derive(Default)]
pub(crate) struct PlantingOptions {
    pub(crate) age: String,
    pub(crate) planted_height: String,
    /// A new area's plants a square metre.
    pub(crate) density: String,
    /// The toposolid a new area's plants stand on, when it was begun with one selected.
    pub(crate) ground: Option<Id>,
    /// The plant type a new area is planted with, picked on the Options Bar: (family, type).
    pub(crate) area_type: Option<(String, String)>,
    /// A planting area's mix as Properties edits it: the area, and each plant's family, type and share as typed.
    pub(crate) mix: Option<(Id, Vec<MixRow>)>,
}

/// One plant of a planting area's mix as Properties edits it: its family, its type and its share as typed.
pub(crate) type MixRow = (String, String, String);

impl BimApp {
    /// The project's plant types, each as (family, type, what the list shows): its type, and its plant's botanical name
    /// where that is not the type's own name.
    pub(crate) fn plant_types(&self) -> Vec<(String, String, String)> {
        let m = &self.session.model;
        let mut out = Vec::new();
        for (name, f) in m.families.iter().filter(|(_, f)| f.category == Category::Planting) {
            for ty in f.types.keys() {
                let botanical = f.plants.get(ty).and_then(|p| p.plant).and_then(|g| m.plant(g)).map(|(e, _)| e.botanical.clone());
                let shown = match botanical {
                    Some(b) if b != *ty => format!("{name}: {ty} ({b})"),
                    _ => format!("{name}: {ty}"),
                };
                out.push((name.clone(), ty.clone(), shown));
            }
        }
        out
    }

    /// Whether what the Component tool is placing is a plant that grows: one with an age to give.
    pub(crate) fn placing_plant(&self) -> bool {
        let m = &self.session.model;
        self.tool == Tool::Component && self.placing().is_some_and(|(f, _)| m.families.get(&f).is_some_and(generic::grows))
    }

    /// Place Plant with type `ty` of planting family `family`: the Component tool, placing it.
    pub(crate) fn place_plant(&mut self, family: &str, ty: &str) {
        self.component = Some((family.to_string(), ty.to_string()));
        self.set_tool(Tool::Component);
        self.component = Some((family.to_string(), ty.to_string()));
    }

    /// Place Plant with a plant of a database: its type made in the generic family of its habit (`plant`), then placed.
    pub(crate) fn place_plant_of(&mut self, plant: &str) {
        let Some(made) = self.run("plant", json!({"plant": plant})) else { return };
        if let (Some(family), Some(ty)) = (made["family"].as_str(), made["type"].as_str()) {
            self.place_plant(family, ty);
            self.status = Status { text: tf("Placing {}: click where it stands.", &[ty]), error: false, folders: Vec::new() };
        }
    }

    /// Place Plant and Planting Area, stacked under Terrain Analysis in the Landscape panel: the Site tab has no width left
    /// for a panel or a column of their own.
    pub(crate) fn planting_buttons(&mut self, ui: &mut Ui, ground: Option<Id>) {
        let tip = msg!(
            "Place Plant: a tree, a shrub or another plant placed where you click. Pick a plant type of the project, or From Database to take any plant of the plant library. Age or Planted Height on the Options Bar say how big it is drawn; with neither it is full grown"
        );
        let on = self.placing_plant();
        let r = crate::stacked_button(ui, Icon::Tree, "Place Plant", on, tip);
        let types = self.plant_types();
        ribbon::choices(ui, &r, false, |ui| {
            if ui.button(t("From Database…")).on_hover_text(t("Pick a plant in the Plant Database, then Place Plant there")).clicked() {
                self.open_plant_database();
            }
            ui.separator();
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                for (family, ty, shown) in &types {
                    if ui.button(shown).clicked() {
                        self.place_plant(family, ty);
                    }
                }
            });
        });
        let tip = msg!(
            "Planting Area: draw a boundary and it is planted with the plant picked for Place Plant, as many a square metre as the Options Bar says. Its plants are worked out, not placed one by one; Bake in Properties makes them single plants"
        );
        let sketching = matches!(self.sketch.as_ref().map(|s| s.of), Some(Of::PlantingArea(_)));
        let level = self.site_level();
        let r =
            ui.add_enabled_ui(level.is_some(), |ui| crate::stacked_button(ui, Icon::PlantingArea, "Planting Area", sketching, tip)).inner;
        if r.on_disabled_hover_text(t("Open a plan or the 3D view first")).clicked()
            && let Some(level) = level
        {
            self.site.planting.ground = ground.filter(|id| matches!(self.session.model.elements.get(*id), Some(Element::Toposolid(_))));
            self.start_site_sketch(Of::PlantingArea(level));
        }
    }

    /// The plant a new planting area is planted with: the one picked on the Options Bar, else what Place Plant last placed,
    /// else the project's first plant type.
    fn area_plant(&self) -> Option<(String, String)> {
        let m = &self.session.model;
        let planting =
            |(f, ty): &(String, String)| m.families.get(f).is_some_and(|f| f.category == Category::Planting && f.types.contains_key(ty));
        self.site
            .planting
            .area_type
            .clone()
            .filter(planting)
            .or_else(|| self.component.clone().filter(planting))
            .or_else(|| self.plant_types().into_iter().next().map(|(f, ty, _)| (f, ty)))
    }

    /// A plant type picked from the project's, shown as `plant_types` names it; the one picked, when one is.
    fn plant_type_combo(
        &self,
        ui: &mut Ui,
        salt: impl std::hash::Hash + std::fmt::Debug,
        label: egui::Id,
        now: &(String, String),
    ) -> Option<(String, String)> {
        let types = self.plant_types();
        let shown = types
            .iter()
            .find(|(f, ty, _)| (f, ty) == (&now.0, &now.1))
            .map_or_else(|| format!("{}: {}", now.0, now.1), |(_, _, s)| s.clone());
        let mut picked = None;
        let r = egui::ComboBox::from_id_salt(("plant-type", salt)).selected_text(shown).width(220.0).show_ui(ui, |ui| {
            for (f, ty, s) in &types {
                if ui.selectable_label((f, ty) == (&now.0, &now.1), s).clicked() {
                    picked = Some((f.clone(), ty.clone()));
                }
            }
        });
        r.response.labelled_by(label);
        picked
    }

    /// The Options Bar while a plant is placed (Age, Planted Height) or a planting area sketched (its plant, Density).
    pub(crate) fn planting_options(&mut self, ui: &mut Ui) {
        let units = self.session.model.units;
        if matches!(self.sketch.as_ref().map(|s| s.of), Some(Of::PlantingArea(_))) {
            let l = ui.label(t("Plant:"));
            match self.area_plant() {
                Some(now) => {
                    if let Some(picked) = self.plant_type_combo(ui, "area", l.id, &now) {
                        self.site.planting.area_type = Some(picked);
                    }
                }
                None => {
                    ui.label(t("No plant type: use Place Plant > From Database first"));
                }
            }
            let l = ui.label(t("Density (plants/m²):"));
            ui.add(TextEdit::singleline(&mut self.site.planting.density).desired_width(48.0).hint_text("1")).labelled_by(l.id);
            if self.site.planting.ground.is_some() {
                ui.label(RichText::new(t("Its plants stand on the selected toposolid.")).color(pal().muted));
            }
            return;
        }
        if !self.placing_plant() {
            return;
        }
        let o = &mut self.site.planting;
        let l = ui.label(t("Age (years):"));
        ui.add(TextEdit::singleline(&mut o.age).desired_width(40.0).hint_text(t("grown"))).labelled_by(l.id).on_hover_text(t(
            "How old the plant is drawn: it grows to its full size over its years to maturity. Blank or 0 draws it full grown",
        ));
        let l = ui.label(t("Planted Height:"));
        ui.add(TextEdit::singleline(&mut o.planted_height).desired_width(56.0).hint_text(units.length(0.0)))
            .labelled_by(l.id)
            .on_hover_text(t("The height it is planted at, which wins over an age. Blank or 0 leaves it to the age"));
    }

    /// `params` of a `component` being placed, with the Age and Planted Height typed for a plant that grows. None, with
    /// the status saying so, when one of them is no number.
    pub(crate) fn plant_params(&mut self, mut params: Value) -> Option<Value> {
        let m = &self.session.model;
        let grows = params["family"].as_str().and_then(|f| m.families.get(f)).is_some_and(generic::grows);
        if !grows {
            return Some(params);
        }
        let (age, height) = (self.site.planting.age.trim().to_string(), self.site.planting.planted_height.trim().to_string());
        if !age.is_empty() {
            match age.replace(',', ".").parse::<f64>().ok().filter(|a| a.is_finite() && *a >= 0.0) {
                Some(a) if a > 0.0 => params["age"] = json!(a),
                Some(_) => {}
                None => {
                    self.status = Status { text: tf("Age: `{}` is not a number of years", &[&age]), error: true, folders: Vec::new() };
                    return None;
                }
            }
        }
        if !height.is_empty() {
            match m.units.parse(&height).filter(|h| h.is_finite() && *h >= 0.0) {
                Some(h) if h > 0.0 => params["planted_height"] = json!(h),
                Some(_) => {}
                None => {
                    self.status = Status { text: tf("Planted Height: `{}` is not a length", &[&height]), error: true, folders: Vec::new() };
                    return None;
                }
            }
        }
        Some(params)
    }

    /// What Finish gives `planting_area` for a boundary sketched on `level`. None, with the status saying why.
    pub(crate) fn planting_area_params(&mut self, level: Id, lines: Value) -> Option<Value> {
        let Some((family, ty)) = self.area_plant() else {
            self.status = Status {
                text: t("There is no plant type to plant it with: use Place Plant > From Database first.").into(),
                error: true,
                folders: Vec::new(),
            };
            return None;
        };
        let typed = self.site.planting.density.trim().replace(',', ".");
        let density = if typed.is_empty() { Some(1.0) } else { typed.parse::<f64>().ok().filter(|d| d.is_finite() && *d > 0.0) };
        let Some(density) = density else {
            self.status = Status { text: tf("Density: `{}` is not a number of plants a m²", &[&typed]), error: true, folders: Vec::new() };
            return None;
        };
        let mut p = json!({"sketch": lines, "plant": {"family": family, "type": ty}, "density": density});
        match self.site.planting.ground.filter(|id| matches!(self.session.model.elements.get(*id), Some(Element::Toposolid(_)))) {
            Some(ground) => p["host"] = json!(ground),
            None => p["level"] = json!(level),
        }
        Some(p)
    }

    /// A planting area's Plants, in Properties: each plant of its mix, its type and its share, and Add Plant; Apply runs
    /// `planting_area` with the mix as edited, and Bake makes its plants components.
    pub(crate) fn planting_mix(&mut self, ui: &mut Ui, model: &bimcraft_core::model::Model, ids: &[Id]) {
        let [id] = ids else { return };
        let Some(Element::PlantingArea(a)) = model.elements.get(*id) else { return };
        let group = "Plants";
        let open = !self.collapsed.contains(group);
        if crate::properties::group_header(ui, t(group), open) && !self.collapsed.remove(group) {
            self.collapsed.insert(group);
        }
        if !open {
            return;
        }
        // The mix as the area has it, until edited.
        if self.site.planting.mix.as_ref().is_none_or(|(of, _)| of != id) {
            let rows = a.mix.iter().map(|s| (s.family.clone(), s.type_name.clone(), format!("{}", s.share))).collect();
            self.site.planting.mix = Some((*id, rows));
        }
        let Some((_, mut rows)) = self.site.planting.mix.take() else { return };
        let mut gone = None;
        egui::Grid::new(("planting-mix", *id)).num_columns(3).spacing([6.0, 4.0]).show(ui, |ui| {
            for (i, (family, ty, share)) in rows.iter_mut().enumerate() {
                let l = ui.label(tf("Plant {}", &[&(i + 1).to_string()]));
                if let Some((f, t)) = self.plant_type_combo(ui, ("mix", i), l.id, &(family.clone(), ty.clone())) {
                    (*family, *ty) = (f, t);
                }
                ui.horizontal(|ui| {
                    ui.add(TextEdit::singleline(share).desired_width(40.0).hint_text(t("even")))
                        .on_hover_text(t("Its share of the area's plants, %; blank, what the others leave, split evenly"));
                    ui.label("%");
                    if ui.small_button("✕").on_hover_text(t("Take this plant out of the mix")).clicked() {
                        gone = Some(i);
                    }
                });
                ui.end_row();
            }
        });
        // A plant taken out or added: the shares split evenly again, each blank, which the command splits evenly.
        let even = |rows: &mut Vec<MixRow>| rows.iter_mut().for_each(|r| r.2.clear());
        if let Some(i) = gone.filter(|_| rows.len() > 1) {
            rows.remove(i);
            even(&mut rows);
        }
        let mut apply = false;
        let mut bake = false;
        ui.horizontal(|ui| {
            // The first plant type the mix has not got yet.
            let next = self.plant_types().into_iter().find(|(f, ty, _)| !rows.iter().any(|r| (&r.0, &r.1) == (f, ty)));
            if ui
                .add_enabled(next.is_some(), egui::Button::new(t("Add Plant")))
                .on_disabled_hover_text(t("Every plant type is in the mix"))
                .clicked()
                && let Some((f, ty, _)) = next
            {
                rows.push((f, ty, String::new()));
                even(&mut rows);
            }
            apply = ui
                .button(t("Apply Plants"))
                .on_hover_text(t("The area planted with these plants; shares left empty split what is left"))
                .clicked();
            bake = ui
                .button(t("Bake"))
                .on_hover_text(t("Its plants made single plants, each to be moved or changed by itself; the area goes"))
                .clicked();
        });
        let mix: Vec<Value> = rows
            .iter()
            .map(|(f, ty, share)| {
                let typed = share.trim().replace(',', ".");
                match typed.parse::<f64>() {
                    Ok(x) => json!({"family": f, "type": ty, "share": x}),
                    Err(_) => json!({"family": f, "type": ty}),
                }
            })
            .collect();
        self.site.planting.mix = Some((*id, rows));
        if apply && self.run("planting_area", json!({"id": id, "mix": mix})).is_some() {
            self.site.planting.mix = None;
        }
        if bake && self.run("planting_area", json!({"id": id, "bake": true})).is_some() {
            self.site.planting.mix = None;
        }
    }
}
