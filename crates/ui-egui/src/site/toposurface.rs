//! Toposurfaces in the window: Site > Import Toposurface > From LandXML, its box (the file's surfaces, positioning, the
//! level, and what to create), Create Toposolid on a toposurface selected, and File > Export > LandXML
//! ([LandXML](../../../../docs/areas/landxml.md)). Each runs a command.

use bimcraft_core::model::{Element, Id};
use bimcraft_i18n::msg;
use egui::{Align, Button, Checkbox, ComboBox, Context, Grid, Id as UiId, Layout, RichText, ScrollArea, TextEdit, Ui};
use serde_json::{Value, json};

use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::style::pal;
use crate::{BimApp, Icon, Status, ribbon};

/// A surface of the file, as the box lists it.
struct Row {
    name: String,
    /// What it is made from, and how much of it: "1,271 points, 2,400 faces".
    holds: String,
    picked: bool,
}

/// The Import LandXML box.
#[derive(Default)]
pub(crate) struct LandXmlBox {
    path: String,
    /// The path its surfaces were read from: read again when the path is another.
    read: String,
    rows: Vec<Row>,
    /// The file's units, its coordinate system and what it holds that is not read, said under the list.
    about: Vec<String>,
    /// Positioning: `center` or `shared`.
    position: &'static str,
    acquire: bool,
    level: Option<Id>,
    /// Create as a toposolid, to edit, rather than a toposurface, kept as it came.
    solid: bool,
    error: Option<String>,
}

impl BimApp {
    /// Site > Model Site > Import Toposurface: its sources, in a list under the button.
    pub(crate) fn import_toposurface_button(&mut self, ui: &mut Ui) {
        let tip = msg!(
            "Import Toposurface: terrain from other software, kept as it came, to show, measure and export; Create Toposolid makes ground to edit from it"
        );
        let active = self.site.landxml.is_some() || self.site.cloud_ground.is_some();
        let r = crate::stacked_button(ui, Icon::Toposurface, "Import Toposurface", active, tip);
        ribbon::choices(ui, &r, false, |ui| {
            ui.set_max_width(240.0);
            if crate::menu_row(ui, Icon::Toposurface, "From LandXML…", msg!("The surfaces of a LandXML file, as they are")).clicked() {
                self.open_landxml_import();
                ui.close();
            }
            let tip = msg!("The ground of a scan placed in the project: its points classified as ground, thinned and triangulated");
            if crate::menu_row(ui, Icon::GroundFromCloud, "From Point Cloud…", tip).clicked() {
                self.open_cloud_ground();
                ui.close();
            }
            let tip = msg!("The ground round the site from open elevation data, for context: a height about every 30 m in most countries");
            if crate::menu_row(ui, Icon::TerrainData, "From Elevation Data…", tip).clicked() {
                self.open_terrain();
                ui.close();
            }
        });
    }

    pub(crate) fn open_landxml_import(&mut self) {
        let level = self.plan_level().or_else(|| self.session.model.levels().first().map(|(id, _)| *id));
        self.site.landxml = Some(LandXmlBox { position: "center", level, ..Default::default() });
    }

    /// The box's file read for what it holds (`landxml_info`): its surfaces listed, all picked.
    fn read_landxml(&mut self) {
        let Some(path) = self.site.landxml.as_ref().map(|b| b.path.trim().to_string()) else { return };
        let read = if path.is_empty() { Err(String::new()) } else { self.exec("landxml_info", &json!({"file": path})) };
        let Some(b) = self.site.landxml.as_mut() else { return };
        b.read = b.path.clone();
        b.rows.clear();
        b.about.clear();
        b.error = None;
        match read {
            Ok(v) => {
                let count = |v: &Value| v.as_u64().unwrap_or(0).to_string();
                for s in v["surfaces"].as_array().into_iter().flatten() {
                    let holds = match s["made_from"].as_str() {
                        Some("tin") => tf("{} points, {} faces", &[&count(&s["points"]), &count(&s["faces"])]),
                        Some("contours") => tf("{} contours, {} points: triangulated", &[&count(&s["contours"]), &count(&s["points"])]),
                        _ => tf("{} points: triangulated", &[&count(&s["points"])]),
                    };
                    b.rows.push(Row { name: s["name"].as_str().unwrap_or_default().to_string(), holds, picked: true });
                }
                if b.rows.is_empty() && v["cg_points"].as_u64().unwrap_or(0) >= 3 {
                    b.about.push(tf("No surface: its {} points come in as one, triangulated.", &[&count(&v["cg_points"])]));
                }
                let units = v["units"].as_str().unwrap_or("meter");
                b.about.push(if v["units_named"] == true {
                    tf("Units: {}", &[units])
                } else {
                    t("Units: none named, metres assumed").to_string()
                });
                let crs = &v["crs"];
                if let Some(name) = crs["name"].as_str().or(crs["epsg"].as_str()) {
                    let code = crs["epsg"].as_str().filter(|c| !name.contains(c)).map_or(String::new(), |c| format!(" (EPSG:{c})"));
                    b.about.push(tf("Coordinate system: {}", &[&format!("{name}{code}")]));
                }
                let left: Vec<String> = v["left_out"].as_object().into_iter().flatten().map(|(k, n)| format!("{} {k}", count(n))).collect();
                if !left.is_empty() {
                    b.about.push(tf("Not read: {}", &[&left.join(", ")]));
                }
            }
            Err(e) if e.is_empty() => {}
            Err(e) => b.error = Some(e),
        }
    }

    fn landxml_window(&mut self, ctx: &Context) {
        if self.site.landxml.as_ref().is_some_and(|b| b.path != b.read && !b.path.trim().is_empty() && !ctx.egui_wants_keyboard_input()) {
            self.read_landxml();
        }
        let levels: Vec<(Id, String)> = self.session.model.levels().into_iter().map(|(id, l)| (id, l.name.clone())).collect();
        let Some(b) = self.site.landxml.as_mut() else { return };
        let (mut ok, mut close, mut browse, mut reread) = (false, false, false, false);
        let r = Modal::new(UiId::unique("site-landxml-import"), t("Import LandXML"))
            .icon(crate::icons::Icon::Toposurface)
            .width(520.0)
            .show(ctx, |ui| {
                crate::popup::body(ui, |ui| {
                    ui.add_space(6.0);
                    Grid::new("site-landxml-grid").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                        let l = ui.label(t("LandXML file"));
                        ui.horizontal(|ui| {
                            let field = ui.add_sized([320.0, 20.0], TextEdit::singleline(&mut b.path)).labelled_by(l.id);
                            reread = field.lost_focus() && b.path != b.read;
                            browse = ui.button(t("Browse…")).clicked();
                        });
                        ui.end_row();
                        let l = ui.label(t("Level"));
                        let shown = levels.iter().find(|(id, _)| Some(*id) == b.level).map_or(String::new(), |(_, n)| n.clone());
                        let c = ComboBox::from_id_salt("site-landxml-level").selected_text(shown).show_ui(ui, |ui| {
                            for (id, n) in &levels {
                                ui.selectable_value(&mut b.level, Some(*id), n);
                            }
                        });
                        c.response
                            .labelled_by(l.id)
                            .on_hover_text(t("Centered, its lowest point lands on this level; a toposolid made from it is hosted on it"));
                        ui.end_row();
                    });
                    ui.add_space(6.0);
                    ui.label(t("Surfaces"));
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.set_min_height(96.0);
                        ui.set_width(ui.available_width());
                        ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                            if b.rows.is_empty() {
                                ui.label(RichText::new(t("Choose a LandXML file to list its surfaces.")).color(pal().muted));
                            }
                            for row in &mut b.rows {
                                ui.horizontal(|ui| {
                                    ui.checkbox(&mut row.picked, &row.name);
                                    ui.label(RichText::new(&row.holds).color(pal().muted));
                                });
                            }
                        });
                    });
                    for line in &b.about {
                        ui.label(RichText::new(line).color(pal().muted));
                    }
                    ui.add_space(6.0);
                    ui.label(t("Positioning"));
                    ui.radio_value(&mut b.position, "center", t("Auto - Center to Center"))
                        .on_hover_text(t("Its middle on the project's origin, its lowest point on the level"));
                    ui.radio_value(&mut b.position, "shared", t("Auto - By Shared Coordinates")).on_hover_text(t(
                        "Its coordinates are the site's (a survey's): it goes where the active location puts them, turned to match",
                    ));
                    ui.add_enabled(b.position == "shared", Checkbox::new(&mut b.acquire, t("Acquire coordinates from it")))
                        .on_hover_text(t("The active location is set from the file's instead, so it lands on the project's origin"));
                    ui.add_space(6.0);
                    ui.label(t("Create as"));
                    ui.radio_value(&mut b.solid, false, t("Toposurface: kept as it came")).on_hover_text(t(
                        "Its points and faces exactly, to show, measure and export; Create Toposolid makes ground from it later",
                    ));
                    ui.radio_value(&mut b.solid, true, t("Toposolid: ground to edit")).on_hover_text(t(
                        "A toposolid of the current type with the surface's points; more than 250,000 are thinned to fit",
                    ));
                    if let Some(e) = &b.error {
                        ui.add_space(6.0);
                        ui.label(RichText::new(e).color(pal().error));
                    }
                });
                crate::popup::footer(ui, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        close = ui.button(t("Cancel")).clicked();
                        ok = ui.add(Button::new(t("OK"))).clicked();
                    });
                });
            });
        if browse {
            let dialog = rfd::AsyncFileDialog::new().add_filter(t("LandXML"), &["xml", "landxml"]);
            self.ask_file(ctx, dialog, false, |app, path| {
                if let Some(b) = app.site.landxml.as_mut() {
                    b.path = path.display().to_string();
                }
                app.read_landxml();
            });
        } else if ok {
            self.landxml_import();
        } else if reread {
            self.read_landxml();
        } else if close || r.should_close() {
            self.site.landxml = None;
        }
    }

    /// Runs `landxml_import` for the box. A refusal stays in the box; what it made is selected.
    fn landxml_import(&mut self) {
        if self.site.landxml.as_ref().is_some_and(|b| b.path != b.read) {
            self.read_landxml();
        }
        let Some(b) = self.site.landxml.as_ref() else { return };
        let fail = |app: &mut BimApp, e: String| {
            if let Some(b) = app.site.landxml.as_mut() {
                b.error = Some(e);
            }
        };
        if b.path.trim().is_empty() {
            return fail(self, t("Choose the LandXML file.").to_string());
        }
        if b.error.is_some() {
            return;
        }
        let Some(level) = b.level else {
            return fail(self, t("Choose the level it goes on.").to_string());
        };
        let mut p = json!({"file": b.path.trim(), "level": level, "position": b.position});
        // The surfaces picked, where the file lists some and not all are.
        if !b.rows.is_empty() {
            let picked: Vec<&str> = b.rows.iter().filter(|r| r.picked).map(|r| r.name.as_str()).collect();
            if picked.is_empty() {
                return fail(self, t("Tick the surfaces to bring in.").to_string());
            }
            if picked.len() < b.rows.len() {
                p["surfaces"] = json!(picked);
            }
        }
        if b.position == "shared" && b.acquire {
            p["acquire"] = json!(true);
        }
        if b.solid {
            p["as"] = json!("toposolid");
            if let Some(ty) = self.types.get("toposolid") {
                p["type"] = json!(ty);
            }
        }
        match self.run("landxml_import", p) {
            Some(v) => {
                self.site.landxml = None;
                let made = v["surfaces"].as_array().cloned().unwrap_or_default();
                self.selection = made.iter().filter_map(|s| s["id"].as_u64()).collect();
                // What came in, and what of the file did not.
                let mut said = vec![tf("Imported {} surfaces from LandXML", &[&made.len().to_string()])];
                let left: Vec<String> =
                    v["left_out"].as_object().into_iter().flatten().map(|(k, n)| format!("{} {k}", n.as_u64().unwrap_or(0))).collect();
                if !left.is_empty() {
                    said.push(tf("not read: {}", &[&left.join(", ")]));
                }
                said.extend(
                    made.iter()
                        .flat_map(|s| s["notes"].as_array().cloned().unwrap_or_default())
                        .filter_map(|n| n.as_str().map(String::from)),
                );
                self.status = Status { text: said.join("; "), error: false, folders: Vec::new() };
                self.fit();
            }
            None => {
                let e = std::mem::take(&mut self.status).text;
                fail(self, e);
            }
        }
    }

    /// The one toposurface selected.
    pub(crate) fn selected_toposurface(&self) -> Option<Id> {
        let &[id] = self.selection.as_slice() else { return None };
        matches!(self.session.model.elements.get(id), Some(Element::Toposurface(_))).then_some(id)
    }

    /// Modify | Toposurfaces > Create Toposolid: ground to edit, of the current toposolid type on the plan's level, from
    /// the toposurface selected, which stays as it is. The toposolid is selected.
    pub(crate) fn create_toposolid_from(&mut self, surface: Id) {
        let mut p = json!({"id": surface});
        if let Some(level) = self.plan_level() {
            p["level"] = json!(level);
        }
        if let Some(ty) = self.types.get("toposolid") {
            p["type"] = json!(ty);
        }
        if let Some(made) = self.run("toposolid_from_toposurface", p) {
            self.selection = made["id"].as_u64().into_iter().collect();
            let notes: Vec<&str> = made["notes"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            if !notes.is_empty() {
                self.status = Status { text: notes.join("; "), error: false, folders: Vec::new() };
            }
        }
    }

    /// File > Export > LandXML: every toposurface and toposolid (or those selected), by the site's coordinates.
    pub(crate) fn export_landxml(&mut self, ctx: &Context) {
        let m = &self.session.model;
        let terrain = |id: &Id| {
            matches!(m.elements.get(*id), Some(Element::Toposurface(_)))
                || matches!(m.elements.get(*id), Some(Element::Toposolid(t)) if t.host.is_none())
        };
        let picked: Vec<Id> = self.selection.iter().copied().filter(terrain).collect();
        let dialog = rfd::AsyncFileDialog::new().add_filter(t("LandXML"), &["xml"]).set_file_name("terrain.xml");
        self.ask_file(ctx, dialog, true, move |app, path| {
            let mut p = json!({"path": path.display().to_string()});
            if !picked.is_empty() {
                p["ids"] = json!(picked);
            }
            if let Some(v) = app.run("landxml_export", p) {
                let n = v["surfaces"].as_array().map_or(0, Vec::len);
                app.status = Status {
                    text: tf("Wrote {} surfaces to {}", &[&n.to_string(), &path.display().to_string()]),
                    error: false,
                    folders: Vec::new(),
                };
            }
        });
    }

    /// Whether the Import LandXML box is open.
    #[cfg(test)]
    pub(crate) fn landxml_box_open(&self) -> bool {
        self.site.landxml.is_some()
    }

    /// The Import LandXML box's file, as a test gives it, read as Browse reads it.
    #[cfg(test)]
    pub(crate) fn set_landxml_path(&mut self, path: &str) {
        if let Some(b) = self.site.landxml.as_mut() {
            b.path = path.to_string();
        }
        self.read_landxml();
    }

    /// The box's surfaces as it lists them, and its error.
    #[cfg(test)]
    pub(crate) fn landxml_listed(&self) -> (Vec<(String, String)>, Option<String>) {
        self.site
            .landxml
            .as_ref()
            .map_or((Vec::new(), None), |b| (b.rows.iter().map(|r| (r.name.clone(), r.holds.clone())).collect(), b.error.clone()))
    }

    pub(crate) fn toposurface_windows(&mut self, ctx: &Context) {
        self.landxml_window(ctx);
        self.cloud_ground_window(ctx);
    }
}
