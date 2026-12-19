//! Manage > Plant Database: BIMCraft's plant library and the project's own databases browsed in one table, searched by
//! any name in any language and filtered; a plant's details with where each value is from; a library plant copied to
//! the project to change; a plant given to a planting family's type; and databases read from and written to files
//! ([planting](../../../docs/areas/planting.md)). Every change is a command.

use bimcraft_core::family::Category;
use bimcraft_core::plants::{HABITS, LEAVES, LIGHT, REGIONS, WATER};
use bimcraft_i18n::msg;
use egui::{Align, Button, ComboBox, Context, Grid, Id as UiId, Layout, RichText, ScrollArea, Sense, TextEdit, Ui};
use serde_json::{Value, json};

use crate::lang::{t, tf};
use crate::popup::{self, Modal};
use crate::style::pal;
use crate::{BimApp, Status};

/// A plant as the table lists it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Row {
    pub(crate) guid: String,
    pub(crate) botanical: String,
    pub(crate) common: String,
    pub(crate) habit: String,
    height: [f64; 2],
    water: String,
    light: String,
    pub(crate) source: String,
}

/// What a project plant's details are being changed to, as typed.
#[derive(Default)]
pub(crate) struct Edit {
    pub(crate) common: String,
    pub(crate) height_from: String,
    pub(crate) height_to: String,
    water: String,
    leaf: String,
}

/// The Plant Database dialog.
pub(crate) struct PlantsDialog {
    /// The layer shown: all (none), `library`, or a database of the project's.
    pub(crate) source: Option<String>,
    pub(crate) search: String,
    pub(crate) habit: String,
    leaf: String,
    water: String,
    light: String,
    region: String,
    pub(crate) rows: Vec<Row>,
    /// What the rows were found for: the search and the filters, as one text.
    found_for: String,
    /// The plant picked, by its GUID.
    pub(crate) picked: Option<String>,
    pub(crate) edit: Edit,
    /// The database a copy, a new plant or an import goes to.
    pub(crate) into: String,
    /// The planting family and the type a plant is given to.
    pub(crate) family: String,
    pub(crate) type_name: String,
    pub(crate) error: String,
    said: String,
    /// The sources and their licences, shown.
    pub(crate) sources: bool,
    /// The databases and the library as `plant_database {}` tells them, read when the dialog opens and after a change.
    listed: Value,
}

const ANY: &str = "";

impl PlantsDialog {
    pub(crate) fn new() -> PlantsDialog {
        PlantsDialog {
            source: None,
            search: String::new(),
            habit: ANY.into(),
            leaf: ANY.into(),
            water: ANY.into(),
            light: ANY.into(),
            region: ANY.into(),
            rows: Vec::new(),
            found_for: "\u{0}".into(),
            picked: None,
            edit: Edit::default(),
            into: t("Project Plants").to_string(),
            family: String::new(),
            type_name: String::new(),
            error: String::new(),
            said: String::new(),
            sources: false,
            listed: Value::Null,
        }
    }

    /// The search as `plant_search` takes it.
    fn query(&self) -> Value {
        let mut q = json!({"query": self.search, "limit": 1000});
        for (key, value) in
            [("habit", &self.habit), ("leaf", &self.leaf), ("water_need", &self.water), ("light", &self.light), ("region", &self.region)]
        {
            if !value.is_empty() {
                q[key] = json!(value);
            }
        }
        if let Some(source) = &self.source {
            q["source"] = json!(source);
        }
        q
    }
}

/// How tall a plant grows, as a person reads it: metres to a decimal, or feet, one figure where the two ends are one.
fn tall(units: bimcraft_core::units::Units, [from, to]: [f64; 2]) -> String {
    let one = |mm: f64| if units.imperial() { format!("{:.0}", mm / 304.8) } else { format!("{}", (mm / 100.0).round() / 10.0) };
    let unit = if units.imperial() { "ft" } else { "m" };
    if (from - to).abs() < 1.0 { format!("{} {unit}", one(to)) } else { format!("{}–{} {unit}", one(from), one(to)) }
}

/// A word of the library as a person reads it: `tree_round` is `Tree round`.
fn word(key: &str) -> String {
    let mut out = key.replace('_', " ");
    if let Some(first) = out.get(0..1) {
        out = format!("{}{}", first.to_uppercase(), out.get(1..).unwrap_or_default());
    }
    out
}

impl BimApp {
    /// Manage > Plant Database.
    pub(crate) fn open_plant_database(&mut self) {
        let mut d = PlantsDialog::new();
        // The first planting family there is, to give a plant to.
        d.family =
            self.session.model.families.iter().find(|(_, f)| f.category == Category::Planting).map(|(n, _)| n.clone()).unwrap_or_default();
        self.plants_dialog = Some(d);
        self.plants_refresh(true);
    }

    /// The dialog's rows found again where its search changed, and (with `lists`) its databases read again.
    pub(crate) fn plants_refresh(&mut self, lists: bool) {
        let Some(d) = self.plants_dialog.as_ref() else { return };
        let q = d.query();
        let key = q.to_string();
        let again = lists || key != d.found_for;
        let listed = if lists { self.exec("plant_database", &json!({})).ok() } else { None };
        let mut rows = None;
        if again {
            // Every match, a thousand at a time.
            let (mut all, mut offset) = (Vec::new(), 0);
            loop {
                let mut page = q.clone();
                page["offset"] = json!(offset);
                let Ok(v) = self.exec("plant_search", &page) else { break };
                let got = v["rows"].as_array().map_or(0, Vec::len);
                for r in v["rows"].as_array().into_iter().flatten() {
                    let text = |k: &str| r[k].as_str().unwrap_or_default().to_string();
                    all.push(Row {
                        guid: text("guid"),
                        botanical: text("botanical"),
                        common: text("common"),
                        habit: text("habit"),
                        height: [r["height"][0].as_f64().unwrap_or(0.0), r["height"][1].as_f64().unwrap_or(0.0)],
                        water: text("water_need"),
                        light: r["light"]
                            .as_array()
                            .map(|l| l.iter().filter_map(Value::as_str).map(word).collect::<Vec<_>>().join(", "))
                            .unwrap_or_default(),
                        source: text("source"),
                    });
                }
                offset += got;
                if got == 0 || offset >= v["total"].as_u64().unwrap_or(0) as usize || offset >= 60_000 {
                    break;
                }
            }
            rows = Some(all);
        }
        let Some(d) = self.plants_dialog.as_mut() else { return };
        if let Some(rows) = rows {
            d.rows = rows;
            d.found_for = key;
            if d.picked.as_ref().is_some_and(|g| !d.rows.iter().any(|r| r.guid == *g)) {
                d.picked = None;
            }
        }
        if let Some(listed) = listed {
            d.listed = listed;
        }
    }

    /// A command of the dialog's run: its refusal said inside the dialog, which stays; what it did said there too.
    fn plants_run(&mut self, command: &str, p: Value, said: impl FnOnce(&Value) -> String) -> bool {
        let done = self.exec(command, &p);
        let ok = done.is_ok();
        if let Some(d) = self.plants_dialog.as_mut() {
            match done {
                Ok(v) => {
                    d.said = said(&v);
                    d.error.clear();
                    d.found_for = "\u{0}".into();
                }
                Err(e) => d.error = e,
            }
        }
        self.plants_refresh(true);
        ok
    }

    /// The picked plant of the library copied to the dialog's database, to be changed there.
    pub(crate) fn plants_copy_to_project(&mut self) {
        let Some((guid, into)) = self.plants_dialog.as_ref().and_then(|d| Some((d.picked.clone()?, d.into.trim().to_string()))) else {
            return;
        };
        if self.plants_run("plant_database", json!({"name": into, "copy_from_library": guid}), |_| tf("Copied to {}.", &[&into])) {
            if let Some(d) = self.plants_dialog.as_mut() {
                d.picked = Some(guid);
            }
            self.plants_edit_from_picked();
        }
    }

    /// The picked plant given to the dialog's family's type.
    pub(crate) fn plants_use_for_type(&mut self) {
        let Some(d) = self.plants_dialog.as_ref() else { return };
        let Some(guid) = d.picked.clone() else { return };
        let (family, ty) = (d.family.clone(), d.type_name.trim().to_string());
        if family.is_empty() || ty.is_empty() {
            if let Some(d) = self.plants_dialog.as_mut() {
                d.error = t("Choose a planting family and name the type the plant is for.").into();
            }
            return;
        }
        let p = json!({"category": "planting", "family": family, "name": ty, "plant": guid});
        self.plants_run("type", p, |_| tf("{}: {} is this plant now.", &[&family, &ty]));
    }

    /// The edit fields filled from the picked plant, where it is the project's.
    pub(crate) fn plants_edit_from_picked(&mut self) {
        let units = self.session.model.units;
        let code = self.session.model.language.code();
        let Some(d) = self.plants_dialog.as_mut() else { return };
        let found = d.picked.as_ref().and_then(|g| bimcraft_core::ids::Guid::parse(g)).and_then(|g| self.session.model.plant(g));
        d.edit = match found {
            Some((e, Some(_))) => Edit {
                common: e.common_in(code).unwrap_or_default().to_string(),
                height_from: units.length(e.mature_height[0]),
                height_to: units.length(e.mature_height[1]),
                water: e.water_need.clone().unwrap_or_default(),
                leaf: e.leaf.clone().unwrap_or_default(),
            },
            _ => Edit::default(),
        };
    }

    /// The edit fields given to the picked plant of the project.
    pub(crate) fn plants_apply_edit(&mut self) {
        let units = self.session.model.units;
        let code = self.session.model.language.code().to_string();
        let Some(d) = self.plants_dialog.as_mut() else { return };
        let Some(guid) = d.picked.clone() else { return };
        let Some(row) = d.rows.iter().find(|r| r.guid == guid).cloned() else { return };
        let (Some(from), Some(to)) = (units.parse(&d.edit.height_from), units.parse(&d.edit.height_to)) else {
            d.error = t("The mature height is two lengths: from, and to.").into();
            return;
        };
        let found = bimcraft_core::ids::Guid::parse(&guid).and_then(|g| self.session.model.plant(g));
        let mut common = found.map(|(e, _)| e.common.clone()).unwrap_or_default();
        match d.edit.common.trim() {
            "" => {
                common.remove(&code);
            }
            name => {
                common.insert(code, name.to_string());
            }
        }
        let opt = |text: &str| if text.is_empty() { Value::Null } else { json!(text) };
        let set = json!({"guid": guid, "common": common, "mature_height": [from, to], "water_need": opt(&d.edit.water), "leaf": opt(&d.edit.leaf)});
        self.plants_run("plant_database", json!({"name": row.source, "set": set}), |_| t("Changed.").to_string());
    }

    fn plants_import(&mut self, ctx: &Context) {
        let dialog = rfd::AsyncFileDialog::new().add_filter(t("Plant databases"), &["xml", "csv", "json"]);
        self.ask_file(ctx, dialog, false, move |app, path| {
            let p = json!({"path": path.display().to_string()});
            app.plants_run("plant_database_import", p, |v| {
                let refused = v["refused"].as_array().map_or(0, Vec::len);
                let text = tf("Read {} plants into {}.", &[&v["read"].to_string(), v["name"].as_str().unwrap_or_default()]);
                if refused > 0 {
                    format!("{text} {}", tf("{} rows were not plants and were left out.", &[&refused.to_string()]))
                } else {
                    text
                }
            });
        });
    }

    fn plants_export(&mut self, ctx: &Context) {
        let Some(d) = self.plants_dialog.as_ref() else { return };
        let name = d.source.clone().unwrap_or_else(|| "library".into());
        let dialog = rfd::AsyncFileDialog::new().add_filter(t("Plant databases"), &["xml", "csv", "json"]).set_file_name("plants.xml");
        self.ask_file(ctx, dialog, true, move |app, path| {
            let p = json!({"path": path.display().to_string(), "name": name});
            app.plants_run("plant_database_export", p, |v| {
                tf("Wrote {} plants to {}", &[&v["plants"].to_string(), &path.display().to_string()])
            });
        });
    }

    /// The Plant Database modal dialog.
    pub(crate) fn plants_window(&mut self, ctx: &Context) {
        if self.plants_dialog.is_none() {
            return;
        }
        // The rows follow what is typed.
        self.plants_refresh(false);
        let Some(mut d) = self.plants_dialog.take() else { return };
        let m = self.session.model.clone();
        let units = m.units;
        let code = m.language.code();
        let (mut close, mut copy, mut use_for, mut apply, mut import, mut export, mut remove, mut picked_now) =
            (false, false, false, false, false, false, false, false);
        let planting: Vec<String> = m.families.iter().filter(|(_, f)| f.category == Category::Planting).map(|(n, _)| n.clone()).collect();
        let r = Modal::new(UiId::new("plant-database-dialog"), t("Plant Database")).width(1040.0).min_height(560.0).show(ctx, |ui| {
            popup::body(ui, |ui| {
                ui.label(
                    RichText::new(t(
                        "BIMCraft's plant library and this project's own plants. Give a plant to a planting type, and the type's parameters are the plant's.",
                    ))
                    .color(pal().muted),
                );
                ui.add_space(6.0);
                if !d.error.is_empty() {
                    ui.label(RichText::new(&d.error).color(pal().error));
                } else if !d.said.is_empty() {
                    ui.label(RichText::new(&d.said).color(pal().muted));
                }
                ui.horizontal_top(|ui| {
                    // Left: the layers.
                    ui.vertical(|ui| {
                        ui.set_width(190.0);
                        ui.label(RichText::new(t("Sources")).strong());
                        if ui.selectable_label(d.source.is_none(), t("All plants")).clicked() {
                            d.source = None;
                        }
                        let count = d.listed["library"]["plants"].as_u64().unwrap_or(0);
                        if ui.selectable_label(d.source.as_deref() == Some("library"), tf("Library ({})", &[&count.to_string()])).clicked() {
                            d.source = Some("library".into());
                        }
                        for database in d.listed["databases"].as_array().into_iter().flatten() {
                            let name = database["name"].as_str().unwrap_or_default();
                            let label = format!("{name} ({})", database["plants"]);
                            if ui.selectable_label(d.source.as_deref() == Some(name), label).clicked() {
                                d.source = Some(name.to_string());
                            }
                        }
                        ui.add_space(8.0);
                        import = ui.button(t("Import…")).on_hover_text(t("Read a file of plants (XML, CSV or JSON) into a database of the project")).clicked();
                        export = ui.button(t("Export…")).on_hover_text(t("Write the source shown to a file")).clicked();
                        let own = d.source.as_ref().filter(|s| *s != "library").cloned();
                        let gone = ui.add_enabled(own.is_some(), Button::new(t("Delete Database")));
                        remove = gone.on_disabled_hover_text(t("Choose a database of the project first")).clicked();
                    });
                    ui.separator();
                    // Centre: the search and the table.
                    ui.vertical(|ui| {
                        ui.set_width(520.0);
                        ui.horizontal(|ui| {
                            let l = ui.label(t("Search:"));
                            ui.add_sized([210.0, 20.0], TextEdit::singleline(&mut d.search).hint_text(t("Any name, in any language")))
                                .labelled_by(l.id);
                            let chip = |ui: &mut Ui, id: &str, label: &str, value: &mut String, among: &[&str]| {
                                let shown = if value.is_empty() { t(label).to_string() } else { word(value) };
                                ComboBox::from_id_salt(id).selected_text(shown).width(86.0).show_ui(ui, |ui| {
                                    ui.selectable_value(value, ANY.to_string(), t("Any"));
                                    for k in among {
                                        ui.selectable_value(value, k.to_string(), word(k));
                                    }
                                });
                            };
                            let mut habits = vec!["tree"];
                            habits.extend(HABITS);
                            chip(ui, "plants-habit", msg!("Habit"), &mut d.habit, &habits);
                            chip(ui, "plants-light", msg!("Light"), &mut d.light, &LIGHT);
                        });
                        ui.horizontal(|ui| {
                            let chip = |ui: &mut Ui, id: &str, label: &str, value: &mut String, among: &[&str]| {
                                let shown = if value.is_empty() { t(label).to_string() } else { word(value) };
                                ComboBox::from_id_salt(id).selected_text(shown).width(120.0).show_ui(ui, |ui| {
                                    ui.selectable_value(value, ANY.to_string(), t("Any"));
                                    for k in among {
                                        ui.selectable_value(value, k.to_string(), word(k));
                                    }
                                });
                            };
                            chip(ui, "plants-leaf", msg!("Leaf"), &mut d.leaf, &LEAVES);
                            chip(ui, "plants-water", msg!("Water"), &mut d.water, &WATER);
                            chip(ui, "plants-region", msg!("Native to"), &mut d.region, &REGIONS[..8]);
                            ui.label(RichText::new(tf("{} plants", &[&d.rows.len().to_string()])).color(pal().muted));
                        });
                        ui.add_space(4.0);
                        let widths = [170.0, 140.0, 80.0, 56.0, 50.0];
                        // A cell of a set width, its text from the left.
                        let cell = |ui: &mut Ui, w: f32, h: f32, add: &mut dyn FnMut(&mut Ui) -> egui::Response| {
                            ui.allocate_ui_with_layout(egui::vec2(w, h), Layout::left_to_right(Align::Center), |ui| {
                                ui.set_width(w);
                                add(ui)
                            })
                            .inner
                        };
                        // Only the rows in sight are laid out, however many there are.
                        let row_height = ui.spacing().interact_size.y;
                        ui.horizontal(|ui| {
                            for (head, w) in [msg!("Botanical Name"), msg!("Common Name"), msg!("Habit"), msg!("Height"), msg!("From")].iter().zip(widths) {
                                cell(ui, w, row_height, &mut |ui| ui.label(RichText::new(t(head)).color(pal().muted)));
                            }
                        });
                        ScrollArea::vertical().id_salt("plants-table").max_height(360.0).auto_shrink([false, false]).show_rows(
                            ui,
                            row_height,
                            d.rows.len(),
                            |ui, range| {
                                for row in d.rows.get(range).unwrap_or_default() {
                                    let on = d.picked.as_deref() == Some(row.guid.as_str());
                                    let line = ui.horizontal(|ui| {
                                        let name = cell(ui, widths[0], row_height, &mut |ui| {
                                            ui.add(Button::selectable(on, RichText::new(&row.botanical).italics()).truncate())
                                        });
                                        for (text, w) in [(row.common.clone(), widths[1]), (word(&row.habit), widths[2]), (tall(units, row.height), widths[3])] {
                                            cell(ui, w, row_height, &mut |ui| ui.add(egui::Label::new(text.as_str()).truncate()));
                                        }
                                        let from = if row.source == "library" { t("Library").to_string() } else { row.source.clone() };
                                        cell(ui, widths[4], row_height, &mut |ui| ui.add(egui::Label::new(RichText::new(from.as_str()).color(pal().muted)).truncate()));
                                        name
                                    });
                                    if line.inner.clicked() || line.response.interact(Sense::click()).clicked() {
                                        d.picked = Some(row.guid.clone());
                                        picked_now = true;
                                    }
                                }
                            },
                        );
                    });
                    ui.separator();
                    // Right: the plant picked.
                    ui.vertical(|ui| {
                        ui.set_width(270.0);
                        let found = d.picked.as_ref().and_then(|g| bimcraft_core::ids::Guid::parse(g)).and_then(|g| m.plant(g));
                        let Some((e, database)) = found else {
                            ui.label(RichText::new(t("Pick a plant to see what is known of it.")).color(pal().muted));
                            return;
                        };
                        ui.label(RichText::new(&e.botanical).strong().italics());
                        if let Some(name) = e.common_in(code) {
                            ui.label(name);
                        }
                        ui.label(RichText::new(database.map_or_else(|| t("From BIMCraft's plant library: read-only").to_string(), |n| tf("In database {}", &[n]))).color(pal().muted).small());
                        ui.add_space(4.0);
                        ScrollArea::vertical().id_salt("plants-details").max_height(250.0).show(ui, |ui| {
                            Grid::new("plants-details-grid").num_columns(2).spacing([10.0, 3.0]).show(ui, |ui| {
                                let list = |l: &Option<Vec<String>>| l.as_ref().map(|l| l.iter().map(|x| word(x)).collect::<Vec<_>>().join(", "));
                                let range = |r: [f64; 2]| tall(units, r);
                                let months = e.bloom.as_ref().map(|b| b.iter().map(u8::to_string).collect::<Vec<_>>().join(", "));
                                let rows: [(&str, &str, Option<String>); 16] = [
                                    (msg!("Family"), "family", e.family.clone()),
                                    (msg!("Habit"), "habit", Some(word(&e.habit))),
                                    (msg!("Leaf Retention"), "leaf", e.leaf.as_deref().map(word)),
                                    (msg!("Mature Height"), "mature_height", Some(range(e.mature_height))),
                                    (msg!("Mature Spread"), "mature_spread", e.mature_spread.map(range)),
                                    (msg!("Growth Rate"), "growth_rate", e.growth_rate.as_deref().map(word)),
                                    (msg!("Water Need"), "water_need", e.water_need.as_deref().map(word)),
                                    (msg!("Minimum Temperature"), "min_temp_c", e.min_temp_c.map(|c| format!("{c} °C"))),
                                    (msg!("Hardiness Zones"), "hardiness_zone", e.hardiness_zone.map(|z| z.to_string())),
                                    (msg!("Light"), "light", list(&e.light)),
                                    (msg!("Soil"), "soil", list(&e.soil)),
                                    (msg!("Soil pH"), "ph", e.ph.map(|[lo, hi]| format!("{lo}–{hi}"))),
                                    (msg!("Bloom Months"), "bloom", months),
                                    (msg!("Uses"), "uses", list(&e.uses)),
                                    (msg!("Native Regions"), "native", e.native.as_ref().map(|n| n.join(", "))),
                                    (msg!("Toxic to Pets"), "toxic_pets", Some(word(&e.toxic_pets))),
                                ];
                                for (name, key, value) in rows {
                                    let Some(value) = value else { continue };
                                    ui.label(RichText::new(t(name)).color(pal().muted));
                                    let shown = ui.add(egui::Label::new(value).wrap());
                                    // Where the value is from, on hover.
                                    if let Some(source) = e.sources.get(key) {
                                        shown.on_hover_text(tf("From: {}", &[source]));
                                    }
                                    ui.end_row();
                                }
                            });
                        });
                        ui.add_space(6.0);
                        match database {
                            None => {
                                ui.horizontal(|ui| {
                                    let l = ui.label(t("Into:"));
                                    ui.add_sized([120.0, 20.0], TextEdit::singleline(&mut d.into)).labelled_by(l.id);
                                });
                                copy = ui
                                    .button(t("Copy to Project to Edit"))
                                    .on_hover_text(t("A copy of this plant in a database of the project, where it can be changed"))
                                    .clicked();
                            }
                            Some(_) => {
                                Grid::new("plants-edit-grid").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
                                    let l = ui.label(t("Common name:"));
                                    ui.add_sized([150.0, 20.0], TextEdit::singleline(&mut d.edit.common)).labelled_by(l.id);
                                    ui.end_row();
                                    let l = ui.label(t("Height from:"));
                                    ui.add_sized([80.0, 20.0], TextEdit::singleline(&mut d.edit.height_from)).labelled_by(l.id);
                                    ui.end_row();
                                    let l = ui.label(t("Height to:"));
                                    ui.add_sized([80.0, 20.0], TextEdit::singleline(&mut d.edit.height_to)).labelled_by(l.id);
                                    ui.end_row();
                                });
                                apply = ui.button(t("Change Plant")).on_hover_text(t("Every type that is this plant follows")).clicked();
                            }
                        }
                        ui.separator();
                        ui.horizontal(|ui| {
                            ComboBox::from_id_salt("plants-family")
                                .selected_text(if d.family.is_empty() { t("No planting family").to_string() } else { d.family.clone() })
                                .width(120.0)
                                .show_ui(ui, |ui| {
                                    for name in &planting {
                                        ui.selectable_value(&mut d.family, name.clone(), name);
                                    }
                                });
                            let l = ui.label(t("Type:"));
                            ui.add_sized([90.0, 20.0], TextEdit::singleline(&mut d.type_name)).labelled_by(l.id);
                        });
                        let can = !planting.is_empty();
                        let b = ui.add_enabled(can, Button::new(t("Use for Type")));
                        use_for = b
                            .on_disabled_hover_text(t("Load a family of the Planting category first"))
                            .on_hover_text(t("The type is made if the family has none of that name, and its parameters are this plant's"))
                            .clicked();
                    });
                });
            });
            popup::footer(ui, |ui| {
                ui.horizontal(|ui| {
                    let version = d.listed["library"]["version"].as_str().unwrap_or("?");
                    let count = d.listed["library"]["plants"].as_u64().unwrap_or(0);
                    ui.label(RichText::new(tf("Plant library of {}: {} plants.", &[version, &count.to_string()])).color(pal().muted).small());
                    if ui.small_button(t("Sources and licences…")).clicked() {
                        d.sources = true;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        close = ui.button(t("Close")).clicked();
                    });
                });
            });
        });
        let closing = close || r.should_close();
        let source = d.source.clone();
        self.plants_dialog = Some(d);
        if picked_now {
            // A type named after the plant, unless one was typed.
            if let Some(d) = self.plants_dialog.as_mut() {
                let row = d.picked.as_ref().and_then(|g| d.rows.iter().find(|r| r.guid == *g));
                if let Some(row) = row {
                    d.type_name = if row.common.is_empty() { row.botanical.clone() } else { row.common.clone() };
                }
            }
            self.plants_edit_from_picked();
        }
        if copy {
            self.plants_copy_to_project();
        } else if use_for {
            self.plants_use_for_type();
        } else if apply {
            self.plants_apply_edit();
        } else if import {
            self.plants_import(ctx);
        } else if export {
            self.plants_export(ctx);
        } else if remove && let Some(name) = source.filter(|s| s != "library") {
            if self.plants_run("plant_database", json!({"name": name, "remove": true}), |_| tf("Deleted database {}.", &[&name]))
                && let Some(d) = self.plants_dialog.as_mut()
            {
                d.source = None;
            }
        } else if closing {
            self.plants_dialog = None;
            self.status = Status::default();
        }
        self.plant_sources_window(ctx);
    }

    /// The library's sources and their licences, as the collector wrote them.
    fn plant_sources_window(&mut self, ctx: &Context) {
        if !self.plants_dialog.as_ref().is_some_and(|d| d.sources) {
            return;
        }
        let mut close = false;
        let r = Modal::new(UiId::new("plant-sources-dialog"), t("Plant Library: Sources and Licences")).width(760.0).show(ctx, |ui| {
            popup::body(ui, |ui| {
                ScrollArea::vertical().max_height(460.0).show(ui, |ui| {
                    ui.add(egui::Label::new(RichText::new(bimcraft_core::plants::SOURCES).monospace().small()).wrap());
                });
            });
            popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    close = ui.button(t("Close")).clicked();
                });
            });
        });
        if (close || r.should_close())
            && let Some(d) = self.plants_dialog.as_mut()
        {
            d.sources = false;
        }
    }
}
