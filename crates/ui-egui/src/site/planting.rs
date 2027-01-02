//! Planting in the window ([planting](../../../../docs/areas/planting.md)): Site > Planting's Place Plant (a plant type
//! of the project, or one picked in the Plant Database, placed as a component with its Age or Planted Height from the
//! Options Bar) and Planting Area (a boundary sketched and planted with the plant being placed). Each runs a command.

use bimcraft_core::family::Category;
use bimcraft_core::model::{Element, Id, Model};
use bimcraft_core::plants::generic;
use bimcraft_i18n::msg;
use egui::{RichText, TextEdit, Ui};
use serde_json::{Value, json};

use crate::lang::{t, tf};
use crate::sketch::Of;
use crate::style::pal;
use crate::{BimApp, Icon, Status, Tool, ribbon};

/// How far apart a new hedge's plants stand unless the Options Bar says, mm.
const HEDGE_SPACING: f64 = 500.0;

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
    /// A new hedge's plants: how far apart, how many rows (0 as 1), and whether every other row is half a place on.
    pub(crate) spacing: String,
    pub(crate) rows: u8,
    pub(crate) stagger: bool,
}

/// One plant of a planting area's mix as Properties edits it: its family, its type, and its share, its age and its planted
/// height as typed.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct MixRow {
    pub(crate) family: String,
    pub(crate) ty: String,
    pub(crate) share: String,
    pub(crate) age: String,
    pub(crate) height: String,
}

/// The months, as a view's season names them.
pub(crate) const MONTHS: [&str; 12] = [
    msg!("January"),
    msg!("February"),
    msg!("March"),
    msg!("April"),
    msg!("May"),
    msg!("June"),
    msg!("July"),
    msg!("August"),
    msg!("September"),
    msg!("October"),
    msg!("November"),
    msg!("December"),
];

/// The project's planting types: family, type, and the two as a list shows them, with the plant's name where that is another.
pub(crate) fn plant_types(m: &Model) -> Vec<(String, String, String)> {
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

impl BimApp {
    /// The project's plant types, each as (family, type, what the list shows): its type, and its plant's botanical name
    /// where that is not the type's own name.
    pub(crate) fn plant_types(&self) -> Vec<(String, String, String)> {
        plant_types(&self.session.model)
    }

    /// Whether what the Component tool is placing is a plant that grows: one with an age to give.
    pub(crate) fn placing_plant(&self) -> bool {
        let m = &self.session.model;
        self.tool == Tool::Component && self.placing().is_some_and(|(f, _)| m.families.get(&f).is_some_and(generic::grows))
    }

    /// Place Plant with type `ty` of planting family `family`: the Component tool, placing it, or a climber's creeper begun.
    pub(crate) fn place_plant(&mut self, family: &str, ty: &str) {
        // One that climbs covers a surface: it is drawn as a creeper.
        if self.climber(family, ty) || self.sketching_creeper() {
            self.start_creeper(Some((family.to_string(), ty.to_string())));
            return;
        }
        self.component = Some((family.to_string(), ty.to_string()));
        self.set_tool(Tool::Component);
        self.component = Some((family.to_string(), ty.to_string()));
    }

    /// Place Plant with a plant of a database: its type made in the generic family of its habit (`plant`), then placed.
    pub(crate) fn place_plant_of(&mut self, plant: &str) {
        let Some(made) = self.run("plant", json!({"plant": plant})) else { return };
        if let (Some(family), Some(ty)) = (made["family"].as_str(), made["type"].as_str()) {
            self.place_plant(family, ty);
            if self.sketching_creeper() {
                return;
            }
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

    /// Site > Hedge: a line drawn and planted in rows with the plant picked on the Options Bar.
    pub(crate) fn hedge_button(&mut self, ui: &mut Ui) {
        let tip = msg!(
            "Hedge: draw a line and plants stand along it, as far apart and in as many rows as the Options Bar says, on the ground under it. It is one element: select it to change its plant, its spacing and its rows in Properties, or to draw its line again"
        );
        let on = matches!(self.sketch.as_ref().map(|s| s.of), Some(Of::Hedge(_)));
        let level = self.site_level();
        let r = ui.add_enabled_ui(level.is_some(), |ui| crate::stacked_button(ui, Icon::Hedge, "Hedge", on, tip)).inner;
        if r.on_disabled_hover_text(t("Open a plan or the 3D view first")).clicked()
            && let Some(level) = level
        {
            self.start_site_sketch(Of::Hedge(level));
        }
    }

    /// The one hedge selected.
    fn hedge_selected(&self) -> Option<Id> {
        match self.selection.as_slice() {
            [id] if matches!(self.session.model.elements.get(*id), Some(Element::Hedge(_))) => Some(*id),
            _ => None,
        }
    }

    /// The Modify tab's Hedge panel, for the one hedge selected: Edit Line, and Bake.
    pub(crate) fn hedge_panel(&mut self, ui: &mut Ui) {
        let Some(id) = self.hedge_selected() else { return };
        ribbon::panel(ui, msg!("Hedge"), |ui| {
            let tip = msg!("Edit Line: draw the line the hedge runs along again; its plants follow");
            if crate::big_button(ui, Icon::Hedge, msg!("Edit Line"), false, tip).clicked() {
                self.edit_hedge_line(id);
            }
            let tip = msg!("Bake: its plants made single plants in one group, each to be moved or changed by itself; the hedge goes");
            if crate::big_button(ui, Icon::Tree, "Bake", false, tip).clicked()
                && let Some(made) = self.run("hedge", json!({"id": id, "bake": true}))
            {
                self.selection = made["group"].as_u64().into_iter().collect();
            }
        });
    }

    /// The level plane Edit Line draws a hedge's line on in the 3D view: as high as its first plant stands.
    pub(crate) fn hedge_plane(&self, id: Id) -> Option<bimcraft_core::walls::Plane> {
        let m = &self.session.model;
        let e = m.elements.get(id)?;
        let bed = bimcraft_core::site::planting::Bed::of(e)?;
        let first = bimcraft_core::site::planting::plants(m, &bed).first().map_or(bed.offset, |c| c.offset);
        Some(bimcraft_core::walls::Plane::flat(m.elevation(bed.level) + first))
    }

    /// Site > Season: the month the open view's plants are drawn in, or none.
    pub(crate) fn season_button(&mut self, ui: &mut Ui) {
        let tip = msg!(
            "Season: the month this view's plants are drawn in. Those that bloom then have their canopy in the colour of their flowers, as the plant database gives them; nothing in the project changes"
        );
        // A plan, a section or an elevation, or the 3D view, whose settings are there once it has any.
        let view = self.graphic_view();
        let now = self.active_view_id().and_then(|v| bimcraft_core::graphics::graphics_of(&self.session.model, v)).and_then(|g| g.season);
        let r = ui.add_enabled_ui(view.is_some(), |ui| crate::stacked_button(ui, Icon::Season, "Season", now.is_some(), tip)).inner;
        let r = r.on_disabled_hover_text(t("Open a plan or the 3D view first"));
        let Some(view) = view else { return };
        let mut picked = None;
        ribbon::choices(ui, &r, false, |ui| {
            if ui.selectable_label(now.is_none(), t("None: in leaf")).clicked() {
                picked = Some(Value::Null);
            }
            ui.separator();
            for (name, month) in MONTHS.iter().zip(1u8..) {
                if ui.selectable_label(now == Some(month), t(name)).clicked() {
                    picked = Some(json!(month));
                }
            }
        });
        if let Some(season) = picked {
            self.run("graphics", json!({"view": view, "season": season}));
        }
    }

    /// Site > Plants: how the 3D view on screen draws its plants.
    pub(crate) fn plants_in_3d_button(&mut self, ui: &mut Ui) {
        let tip = msg!(
            "Plants: how this 3D view draws its plants, planting areas and hedges. None leaves them out; Simple is their plain shapes; Low Poly is shapes of flat facets with no outlines, but in Hidden Line. Nothing in the project changes"
        );
        let view = if self.sheet == crate::Sheet::View3D { self.graphic_view() } else { None };
        let now = self
            .active_3d()
            .and_then(|v| bimcraft_core::graphics::graphics_of(&self.session.model, v))
            .map(|g| g.plants)
            .unwrap_or_default();
        let on = view.is_some() && !now.is_simple();
        let r = ui.add_enabled_ui(view.is_some(), |ui| crate::stacked_button(ui, Icon::PlantsIn3d, "Plants", on, tip)).inner;
        let r = r.on_disabled_hover_text(t("Open the 3D view first"));
        let Some(view) = view else { return };
        let mut picked = None;
        ribbon::choices(ui, &r, false, |ui| {
            for plants in bimcraft_core::graphics::Plants::ALL {
                if ui.selectable_label(now == plants, t(plants.label())).clicked() {
                    picked = Some(plants);
                }
            }
        });
        if let Some(plants) = picked {
            self.run("graphics", json!({"view": view, "plants": plants.key()}));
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

    /// The Options Bar's Age and Planted Height, for the plants to come.
    fn plant_sizes(&mut self, ui: &mut Ui) {
        let units = self.session.model.units;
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

    /// The Options Bar while a plant is placed (Age, Planted Height), a planting area sketched (its plant, Density) or a
    /// hedge drawn (its plant, Spacing, Rows, Stagger); the last two with the sizes too, where their plant grows.
    pub(crate) fn planting_options(&mut self, ui: &mut Ui) {
        self.creeper_options(ui);
        let units = self.session.model.units;
        let hedge = matches!(self.sketch.as_ref().map(|s| s.of), Some(Of::Hedge(_)));
        if hedge || matches!(self.sketch.as_ref().map(|s| s.of), Some(Of::PlantingArea(_))) {
            let grows = self.area_plant().is_some_and(|(f, _)| self.session.model.families.get(&f).is_some_and(generic::grows));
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
            if hedge {
                let o = &mut self.site.planting;
                let l = ui.label(t("Spacing:"));
                ui.add(TextEdit::singleline(&mut o.spacing).desired_width(56.0).hint_text(units.length(HEDGE_SPACING)))
                    .labelled_by(l.id)
                    .on_hover_text(t("How far apart the plants stand along the line, and the rows from each other"));
                let l = ui.label(t("Rows:"));
                let r = egui::ComboBox::from_id_salt("hedge-rows").width(40.0).selected_text(o.rows.max(1).to_string()).show_ui(ui, |ui| {
                    for n in 1..=3u8 {
                        ui.selectable_value(&mut o.rows, n, n.to_string());
                    }
                });
                r.response.labelled_by(l.id);
                ui.add_enabled(o.rows > 1, egui::Checkbox::new(&mut o.stagger, t("Stagger")))
                    .on_hover_text(t("Every other row half a place on"));
                if grows {
                    self.plant_sizes(ui);
                }
                return;
            }
            let l = ui.label(t("Density (plants/m²):"));
            ui.add(TextEdit::singleline(&mut self.site.planting.density).desired_width(48.0).hint_text("1")).labelled_by(l.id);
            if grows {
                self.plant_sizes(ui);
            }
            if self.site.planting.ground.is_some() {
                ui.label(RichText::new(t("Its plants stand on the selected toposolid.")).color(pal().muted));
            }
            return;
        }
        if !self.placing_plant() {
            return;
        }
        self.plant_sizes(ui);
    }

    /// What Finish gives `hedge` for a line drawn on `level`. None, with the status saying why.
    pub(crate) fn hedge_params(&mut self, level: Id, line: Vec<bimcraft_core::geom::P2>) -> Option<Value> {
        let Some((family, ty)) = self.area_plant() else {
            self.status = Status {
                text: t("There is no plant type to plant it with: use Place Plant > From Database first.").into(),
                error: true,
                folders: Vec::new(),
            };
            return None;
        };
        let typed = self.site.planting.spacing.trim().to_string();
        let spacing = if typed.is_empty() {
            Some(HEDGE_SPACING)
        } else {
            self.session.model.units.parse(&typed).filter(|x| x.is_finite() && *x > 0.0)
        };
        let Some(spacing) = spacing else {
            self.status = Status { text: tf("{}: `{}` is not a length", &[t("Spacing"), &typed]), error: true, folders: Vec::new() };
            return None;
        };
        let o = &self.site.planting;
        let p = json!({"line": line, "plant": {"family": family, "type": ty}, "spacing": spacing, "rows": o.rows.max(1),
                       "stagger": o.stagger && o.rows > 1, "rotate": "random", "level": level});
        self.sized(p, &family)
    }

    /// `params` of a `component` being placed, with the Age and Planted Height typed for a plant that grows. None, with
    /// the status saying so, when one of them is no number.
    pub(crate) fn plant_params(&mut self, params: Value) -> Option<Value> {
        let family = params["family"].as_str().unwrap_or_default().to_string();
        self.sized(params, &family)
    }

    /// `params` of a command that plants family `family`, with the Age and Planted Height typed where it grows.
    fn sized(&mut self, mut params: Value, family: &str) -> Option<Value> {
        let m = &self.session.model;
        if !m.families.get(family).is_some_and(generic::grows) {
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
        self.sized(p, &family)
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
            let units = model.units;
            let rows = a
                .mix
                .iter()
                .map(|s| MixRow {
                    family: s.family.clone(),
                    ty: s.type_name.clone(),
                    share: format!("{}", s.share),
                    age: s.age.map(|a| a.to_string()).unwrap_or_default(),
                    height: s.planted_height.map(|h| units.length(h)).unwrap_or_default(),
                })
                .collect();
            self.site.planting.mix = Some((*id, rows));
        }
        let Some((_, mut rows)) = self.site.planting.mix.take() else { return };
        let mut gone = None;
        egui::Grid::new(("planting-mix", *id)).num_columns(3).spacing([6.0, 4.0]).show(ui, |ui| {
            for (i, MixRow { family, ty, share, age, height }) in rows.iter_mut().enumerate() {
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
                // How old or how high this plant stands, on a line of its own under it.
                if model.families.get(family.as_str()).is_some_and(generic::grows) {
                    ui.label("");
                    ui.horizontal(|ui| {
                        let l = ui.label(RichText::new(t("Age (years):")).color(pal().muted));
                        ui.add(TextEdit::singleline(age).desired_width(34.0).hint_text(t("grown"))).labelled_by(l.id);
                        let l = ui.label(RichText::new(t("Height:")).color(pal().muted));
                        ui.add(TextEdit::singleline(height).desired_width(48.0).hint_text(t("by age")))
                            .labelled_by(l.id)
                            .on_hover_text(t("The height it is planted at, which wins over an age. Blank or 0 leaves it to the age"));
                    });
                    ui.end_row();
                }
            }
        });
        // A plant taken out or added: the shares split evenly again, each blank, which the command splits evenly.
        let even = |rows: &mut Vec<MixRow>| rows.iter_mut().for_each(|r| r.share.clear());
        if let Some(i) = gone.filter(|_| rows.len() > 1) {
            rows.remove(i);
            even(&mut rows);
        }
        let mut apply = false;
        let mut bake = false;
        ui.horizontal(|ui| {
            // The first plant type the mix has not got yet.
            let next = self.plant_types().into_iter().find(|(f, ty, _)| !rows.iter().any(|r| (&r.family, &r.ty) == (f, ty)));
            if ui
                .add_enabled(next.is_some(), egui::Button::new(t("Add Plant")))
                .on_disabled_hover_text(t("Every plant type is in the mix"))
                .clicked()
                && let Some((f, ty, _)) = next
            {
                rows.push(MixRow { family: f, ty, ..MixRow::default() });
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
        // What is typed that is no number goes as it is typed, and the command says what is wrong with it.
        let number = |typed: &str| match typed.trim() {
            "" => Value::Null,
            t => t.replace(',', ".").parse::<f64>().map_or_else(|_| json!(t), |x| json!(x)),
        };
        let mix: Vec<Value> = rows
            .iter()
            .map(|r| {
                let mut one = json!({"family": r.family, "type": r.ty, "share": number(&r.share)});
                if model.families.get(&r.family).is_some_and(generic::grows) {
                    one["age"] = number(&r.age);
                    let typed = r.height.trim();
                    one["planted_height"] = match typed {
                        "" => Value::Null,
                        typed => model.units.parse(typed).map_or_else(|| json!(typed), |h| json!(h)),
                    };
                }
                one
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
