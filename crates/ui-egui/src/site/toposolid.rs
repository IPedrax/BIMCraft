//! The Site tab's ground tools, after Revit's Massing & Site: Toposolid (by sketch or points, or Create from Import), Toposolid
//! Smooth Shading, Sub-Divide, Simplify Surface and Label Contours. Each runs a command; Edit Boundary and the shape tools are
//! the shared sketch's and Shape Editing's ([the site](../../../../docs/areas/site.md)).

use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Id, Model};
use bimcraft_core::render::View;
use bimcraft_i18n::msg;
use egui::{
    Align, Align2, Button, Checkbox, ComboBox, Context, Grid, Id as UiId, Layout, Rect, RichText, Shape, Stroke, TextEdit, Ui, vec2,
};
use serde_json::{Value, json};

use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::properties::number;
use crate::sketch::Of;
use crate::style::pal;
use crate::{BimApp, Icon, Status, Tool, big_button, panel, ribbon};

/// Where Create from Import reads the ground from.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Source {
    /// A points file: CSV or text, a point to a line.
    File,
    /// A drawing the project holds, its points and lines at their elevations.
    Cad,
}

/// The Create from Import box.
pub(crate) struct ImportBox {
    source: Source,
    path: String,
    order: &'static str,
    units: &'static str,
    /// The drawing, as its CAD import's id.
    cad: Option<Id>,
    /// A points file's Positioning: `center` (its middle on the origin, its lowest point on the level) or `shared` (where the
    /// site's coordinates put it).
    position: &'static str,
    /// By shared coordinates: the site taken from the file instead (Acquire Coordinates).
    acquire: bool,
    /// The level it is hosted on: the plan's, else the lowest.
    level: Option<Id>,
    /// The drawing's layers to read, comma-separated; blank, all.
    layers: String,
    simplify: String,
    loops: String,
    /// Drop outliers: spikes and holes left out of the survey, and said afterwards.
    outliers: bool,
    error: Option<String>,
}

/// The Graded Region box: the ground to grade, the phases the proposed ground can be made in, and the one chosen.
pub(crate) struct GradedBox {
    id: Id,
    phases: Vec<String>,
    pub(crate) phase: String,
    pub(crate) error: Option<String>,
}

/// The Simplify Surface box: the toposolid, and the share of its points to keep, %.
pub(crate) struct SimplifyBox {
    id: Id,
    keep: String,
    error: Option<String>,
}

/// The orders a points file's columns may be in, as `toposolid_import` names them, and as the box shows them.
const ORDERS: [(&str, &str); 4] = [
    ("xyz", msg!("X, Y, Z")),
    ("yxz", msg!("Y, X, Z")),
    ("pnezd", msg!("Point, Northing, Easting, Z, Description")),
    ("penzd", msg!("Point, Easting, Northing, Z, Description")),
];

/// The units a points file may be in.
const UNITS: [(&str, &str); 5] = [("m", "m"), ("mm", "mm"), ("cm", "cm"), ("ft", "ft"), ("in", "in")];

impl BimApp {
    /// The Site tab: the ground (Model Site), what changes it (Modify Site), and what stands round it (Context).
    pub(crate) fn site_tab(&mut self, ui: &mut Ui) {
        panel(ui, msg!("Model Site"), |ui| {
            let on =
                matches!(self.sketch.as_ref().map(|s| s.of), Some(Of::Toposolid(_))) || matches!(self.tool, Tool::ToposolidPoints { .. });
            let tip = msg!(
                "Toposolid: sketch its boundary on the plan's level, or click points with heights; its points and split lines shape its top"
            );
            let r = big_button(ui, Icon::Toposolid, "Toposolid", on, tip);
            ribbon::choices(ui, &r, false, |ui| {
                ui.set_max_width(240.0);
                let tip = msg!("Sketch the boundary on the plan's level");
                if crate::menu_row(ui, Icon::Toposolid, "By Sketch", tip).clicked() {
                    self.toposolid_tool();
                    ui.close();
                }
                let tip = msg!("Click points, each with its height; their outline is the boundary");
                if crate::menu_row(ui, Icon::ToposolidPoints, "By Points", tip).clicked() {
                    self.toposolid_by_points_tool();
                    ui.close();
                }
            });
            // What brings ground in, stacked: the tab keeps every panel in sight at the window's usual width.
            crate::stacked(ui, |ui| {
                let tip = msg!(
                    "Create from Import: a toposolid from a points file (CSV or text) or a drawing's points and contours at their elevations"
                );
                if crate::stacked_button(ui, Icon::ImportCad, "Create from Import", self.site.import.is_some(), tip).clicked() {
                    self.open_toposolid_import();
                }
                self.import_toposurface_button(ui);
                self.flat_contours_button(ui);
            });
        });
        let toposolid = self.selected_toposolid();
        let ground = toposolid.filter(|(_, sub)| !sub).map(|(id, _)| id);
        panel(ui, msg!("Modify Site"), |ui| {
            let on = matches!(self.sketch.as_ref().map(|s| s.of), Some(Of::PropertyLine(_)));
            let tip = msg!("Property Line: sketch the site's boundary; plans draw it dash-dot with its name and area");
            if big_button(ui, Icon::Line, "Property Line", on, tip).clicked() {
                match self.site_level() {
                    Some(level) => self.start_site_sketch(Of::PropertyLine(level)),
                    None => {
                        let text = t("Open a plan or the 3D view to sketch a property line in.").into();
                        self.status = Status { text, error: true, folders: Vec::new() }
                    }
                }
            }
            let why = msg!("Select one toposolid first");
            let on = matches!(self.sketch.as_ref().map(|s| s.of), Some(Of::Subdivide(_)));
            let tip = msg!("Sub-Divide: sketch a region of the selected toposolid with its own type and offset, as a path or a pad");
            let r = ui.add_enabled_ui(ground.is_some(), |ui| big_button(ui, Icon::Subdivide, "Sub-Divide", on, tip)).inner;
            if r.on_disabled_hover_text(t(why)).clicked()
                && let Some(id) = ground
            {
                self.start_site_sketch(Of::Subdivide(id));
            }
            // Simplify Surface and Label Contours stacked too, for the room the rest of the tab needs.
            crate::stacked(ui, |ui| {
                let tip = msg!("Simplify Surface: keep the share of the selected toposolid's points that shape its top most");
                let r = ui
                    .add_enabled_ui(ground.is_some(), |ui| crate::stacked_button(ui, Icon::ResetShape, "Simplify Surface", false, tip))
                    .inner;
                if r.on_disabled_hover_text(t(why)).clicked()
                    && let Some(id) = ground
                {
                    self.site.simplify = Some(SimplifyBox { id, keep: "50".into(), error: None });
                }
                let on = matches!(self.tool, Tool::LabelContours(..));
                let tip =
                    msg!("Label Contours: draw a line across the selected toposolid's contours; each one it crosses reads its elevation");
                let r = ui
                    .add_enabled_ui(toposolid.is_some(), |ui| crate::stacked_button(ui, Icon::LabelContours, "Label Contours", on, tip))
                    .inner;
                if r.on_disabled_hover_text(t(why)).clicked()
                    && let Some((id, _)) = toposolid
                {
                    self.set_tool(Tool::LabelContours(id, None));
                }
                self.site_check_button(ui);
            });
            // Graded Region, Excavate and Remove Excavation stacked three high, so the tab keeps every panel in sight.
            crate::stacked(ui, |ui| {
                // Graded Region: the ground selected kept as existing, and a copy of it made the proposed ground to shape.
                let tip = msg!(
                    "Graded Region: keep the selected toposolid as the existing ground, demolished in the next phase, and edit a copy of it as the proposed ground; Cut and Fill are worked out between the two"
                );
                let on = self.site.graded.is_some();
                let r =
                    ui.add_enabled_ui(ground.is_some(), |ui| crate::stacked_button(ui, Icon::GradedRegion, "Graded Region", on, tip)).inner;
                if r.on_disabled_hover_text(t(why)).clicked()
                    && let Some(id) = ground
                {
                    self.open_graded_region(id);
                }
                // Excavate: the toposolid selected, alone or with what is to dig it; Remove Excavation: with what cuts it, or alone.
                self.excavate_button(ui, true);
                let (dig, cutters, cut_by) = self.excavation_selected();
                let tip = msg!(
                    "Remove Excavation: make the selected toposolid whole again where the elements selected with it cut it; alone, everywhere"
                );
                let remove: Vec<Id> = cutters.iter().copied().filter(|c| cut_by.contains(c)).collect();
                let can = dig.is_some() && !cut_by.is_empty() && (cutters.is_empty() || !remove.is_empty());
                let r =
                    ui.add_enabled_ui(can, |ui| crate::stacked_button(ui, Icon::RemoveExcavation, "Remove Excavation", false, tip)).inner;
                if r.on_disabled_hover_text(t("Select a toposolid that is excavated")).clicked()
                    && let Some(id) = dig
                {
                    let p = if remove.is_empty() { json!({"id": id, "clear": true}) } else { json!({"id": id, "remove": remove}) };
                    if self.run("excavate", p).is_some() {
                        self.selection = vec![id];
                    }
                }
            });
        });
        self.surface_panel(ui, ground);
        self.landscape_panel(ui, ground);
        self.site_panels(ui);
    }

    /// What Excavate works on: the one toposolid of its own in the selection that the rest could cut, the rest of the
    /// selection when all of it can cut, and what cuts that toposolid now.
    pub(crate) fn excavation_selected(&self) -> (Option<Id>, Vec<Id>, Vec<Id>) {
        let m = &self.session.model;
        let grounds: Vec<Id> = self
            .selection
            .iter()
            .copied()
            .filter(|id| matches!(m.elements.get(*id), Some(Element::Toposolid(t)) if t.host.is_none()))
            .collect();
        // One toposolid: it is the ground. Several: the first selected is, and the others cut it.
        let Some(&ground) = grounds.first() else { return (None, Vec::new(), Vec::new()) };
        let host = m.guid(ground);
        let others: Vec<Id> = self.selection.iter().copied().filter(|id| *id != ground).collect();
        if others.iter().any(|id| bimcraft_core::site::excavate::refusal(m, ground, host, *id).is_some()) {
            return (None, Vec::new(), Vec::new());
        }
        let cut_by = match m.elements.get(ground) {
            Some(Element::Toposolid(t)) => t.excavated_by.iter().filter_map(|g| m.elements.id(*g)).collect(),
            _ => Vec::new(),
        };
        (Some(ground), others, cut_by)
    }

    /// The one toposolid selected, and whether it is a sub-division.
    fn selected_toposolid(&self) -> Option<(Id, bool)> {
        let &[id] = self.selection.as_slice() else { return None };
        match self.session.model.elements.get(id) {
            Some(Element::Toposolid(t)) => Some((id, t.host.is_some())),
            _ => None,
        }
    }

    /// Site > Toposolid (TS): its boundary sketched on the plan's level.
    pub(crate) fn toposolid_tool(&mut self) {
        match self.site_level() {
            Some(level) => {
                self.selection.clear();
                self.start_site_sketch(Of::Toposolid(level));
            }
            None => {
                let text = t("Open a plan or the 3D view to sketch a toposolid in.").into();
                self.status = Status { text, error: true, folders: Vec::new() }
            }
        }
    }

    /// Site > Toposolid > By Points: click points in the plan, each at the Options Bar's elevation, then Finish Edit Mode
    /// makes the toposolid.
    pub(crate) fn toposolid_by_points_tool(&mut self) {
        match self.site_level() {
            Some(_) => {
                if self.site.points_elevation.trim().is_empty() {
                    self.site.points_elevation = "0".into();
                }
                self.set_tool(Tool::ToposolidPoints { points: Vec::new(), undo: false });
            }
            None => {
                let text = t("Open a plan or the 3D view to place toposolid points in.").into();
                self.status = Status { text, error: true, folders: Vec::new() }
            }
        }
    }

    /// The absolute elevation (project z, mm) a point clicked now gets: the Options Bar's Elevation, relative to `level`
    /// unless Absolute Elevation is on.
    pub(crate) fn toposolid_point_elevation(&self, m: &Model, level: Id) -> Result<f64, String> {
        let text = self.site.points_elevation.trim();
        let value =
            if text.is_empty() { 0.0 } else { m.units.parse(text).ok_or_else(|| tf("Elevation: `{}` is not a length", &[text]))? };
        Ok(if self.site.points_absolute { value } else { m.elevation(level) + value })
    }

    /// How many points the By Points tool holds, while it is on.
    #[cfg(test)]
    pub(crate) fn pending_toposolid_points(&self) -> usize {
        match &self.tool {
            Tool::ToposolidPoints { points, .. } => points.len(),
            _ => 0,
        }
    }

    /// Whether By Points outlines the points with a concave hull.
    #[cfg(test)]
    pub(crate) fn site_points_concave(&self) -> bool {
        self.site.points_concave
    }

    /// Finish Edit Mode for By Points: one `toposolid` of the points clicked, selected; a refusal stays in the tool.
    pub(crate) fn finish_toposolid_points(&mut self) {
        let Tool::ToposolidPoints { points, .. } = &self.tool else { return };
        let points = points.clone();
        let Some(level) = self.site_level() else {
            let text = t("Open a plan or the 3D view to place toposolid points in.").into();
            self.status = Status { text, error: true, folders: Vec::new() };
            return;
        };
        let mut p = json!({
            "points": points,
            "level": level,
            "outline": if self.site.points_concave { "concave" } else { "hull" },
        });
        if let Some(ty) = self.types.get("toposolid") {
            p["type"] = json!(ty);
        }
        if let Some(made) = self.run("toposolid", p) {
            self.tool = Tool::Modify;
            self.selection = made["id"].as_u64().into_iter().collect();
        }
    }

    /// Cancel Edit Mode for By Points: the points dropped, nothing made.
    pub(crate) fn cancel_toposolid_points(&mut self) {
        self.tool = Tool::Modify;
        self.typed.clear();
        self.status = Status::default();
    }

    /// By Points' marks in a plan: each point a cross with its height beside it, and a dashed preview of the outline once
    /// there are three points.
    pub(crate) fn toposolid_points_overlay(&self, ui: &Ui, m: &Model, view: &View, rect: Rect, level: Id, points: &[[f64; 3]]) {
        let p = ui.painter_at(rect);
        let at = |q: P2| {
            let (x, y) = view.px(q);
            rect.min + vec2(x, y)
        };
        // The outline the points would make, dashed.
        if points.len() >= 3 {
            let kind = if self.site.points_concave {
                bimcraft_core::site::points::Outline::Concave
            } else {
                bimcraft_core::site::points::Outline::Hull
            };
            if let Ok(ring) = bimcraft_core::site::points::outline(points, kind, None) {
                let mut screen: Vec<egui::Pos2> = ring.iter().map(|q| at(*q)).collect();
                if let Some(&first) = screen.first() {
                    screen.push(first);
                }
                p.extend(Shape::dashed_line(&screen, Stroke::new(1.0, pal().accent), 6.0, 4.0));
            }
        }
        let base = m.elevation(level);
        let stroke = Stroke::new(2.0, pal().accent);
        for &[x, y, z] in points {
            let c = at(P2(x, y));
            if !c.is_finite() || !rect.contains(c) {
                continue;
            }
            let s = 5.0;
            p.line_segment([c - vec2(s, 0.0), c + vec2(s, 0.0)], stroke);
            p.line_segment([c - vec2(0.0, s), c + vec2(0.0, s)], stroke);
            p.circle_stroke(c, 2.5, stroke);
            let shown = if self.site.points_absolute { z } else { z - base };
            crate::canvas::tag(&p, c + vec2(8.0, -8.0), Align2::LEFT_BOTTOM, m.length(shown));
        }
    }

    fn open_toposolid_import(&mut self) {
        let level = self.plan_level().or_else(|| self.session.model.levels().first().map(|(id, _)| *id));
        let m = &self.session.model;
        let cad = m.elements.iter().find(|(_, e)| matches!(e, Element::CadImport(_))).map(|(id, _)| *id);
        self.site.import = Some(ImportBox {
            source: if cad.is_some() { Source::Cad } else { Source::File },
            path: String::new(),
            order: "xyz",
            units: "m",
            cad,
            position: "center",
            acquire: false,
            level,
            layers: String::new(),
            simplify: m.units.length(50.0),
            loops: "0".into(),
            outliers: true,
            error: None,
        });
    }

    fn import_window(&mut self, ctx: &Context) {
        let units = self.session.model.units;
        let cads: Vec<(Id, String)> = self
            .session
            .model
            .elements
            .iter()
            .filter_map(|(id, e)| match e {
                Element::CadImport(c) => Some((*id, format!("{} ({id})", c.cad))),
                _ => None,
            })
            .collect();
        let levels: Vec<(Id, String)> = self.session.model.levels().into_iter().map(|(id, l)| (id, l.name.clone())).collect();
        let Some(b) = self.site.import.as_mut() else { return };
        let (mut ok, mut close, mut browse, mut flat) = (false, false, false, false);
        let r = Modal::new(UiId::unique("site-toposolid-import"), t("Create from Import")).icon(crate::icons::Icon::Toposolid).width(500.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.add_space(6.0);
                ui.radio_value(&mut b.source, Source::File, t("A points file: CSV or text, a point to a line"));
                ui.add_enabled_ui(!cads.is_empty(), |ui| {
                    ui.radio_value(&mut b.source, Source::Cad, t("A drawing the project holds: its points and lines at their elevations"))
                });
                ui.add_space(6.0);
                Grid::new("site-toposolid-import-grid").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                    let l = ui.label(t("Level"));
                    let shown = levels.iter().find(|(id, _)| Some(*id) == b.level).map_or(String::new(), |(_, n)| n.clone());
                    let c = ComboBox::from_id_salt("site-import-level").selected_text(shown).show_ui(ui, |ui| {
                        for (id, n) in &levels {
                            ui.selectable_value(&mut b.level, Some(*id), n);
                        }
                    });
                    c.response.labelled_by(l.id).on_hover_text(t(
                        "The level it is hosted on. By shared coordinates it lands at the site's heights whichever level hosts it",
                    ));
                    ui.end_row();
                    match b.source {
                        Source::File => {
                            let l = ui.label(t("Points file"));
                            ui.horizontal(|ui| {
                                ui.add_sized([300.0, 20.0], TextEdit::singleline(&mut b.path)).labelled_by(l.id);
                                browse = ui.button(t("Browse…")).clicked();
                            });
                            ui.end_row();
                            ui.label(t("Columns"));
                            let shown = ORDERS.iter().find(|(k, _)| *k == b.order).map_or("", |(_, s)| *s);
                            ComboBox::from_id_salt("site-import-order").selected_text(t(shown)).show_ui(ui, |ui| {
                                for (k, s) in ORDERS {
                                    ui.selectable_value(&mut b.order, k, t(s));
                                }
                            });
                            ui.end_row();
                            ui.label(t("Units"));
                            ComboBox::from_id_salt("site-import-units").selected_text(b.units).show_ui(ui, |ui| {
                                for (k, s) in UNITS {
                                    ui.selectable_value(&mut b.units, k, s);
                                }
                            });
                            ui.end_row();
                        }
                        Source::Cad => {
                            ui.label(t("Drawing"));
                            let shown = cads.iter().find(|(id, _)| Some(*id) == b.cad).map_or(String::new(), |(_, s)| s.clone());
                            ComboBox::from_id_salt("site-import-cad").selected_text(shown).show_ui(ui, |ui| {
                                for (id, s) in &cads {
                                    ui.selectable_value(&mut b.cad, Some(*id), s);
                                }
                            });
                            ui.end_row();
                            let l = ui.label(t("Layers"));
                            ui.add_sized([300.0, 20.0], TextEdit::singleline(&mut b.layers).hint_text(t("All, or names with commas")))
                                .labelled_by(l.id);
                            ui.end_row();
                            ui.label("");
                            flat = ui
                                .link(t("Its contours are flat? Give them heights…"))
                                .on_hover_text(t("Flat Contours: works out each contour's height from how they lie"))
                                .clicked();
                            ui.end_row();
                        }
                    }
                    let l = ui.label(t("Simplify within"));
                    ui.add_sized([120.0, 20.0], TextEdit::singleline(&mut b.simplify).hint_text(units.name())).labelled_by(l.id);
                    ui.end_row();
                    let l = ui.label(t("Ignore loops under (m²)"));
                    ui.add_sized([120.0, 20.0], TextEdit::singleline(&mut b.loops)).labelled_by(l.id);
                    ui.end_row();
                });
                ui.label(
                    RichText::new(t("Points closer than Simplify within to the surface the others make are left out.")).color(pal().muted),
                );
                if b.source == Source::File {
                    ui.add_space(6.0);
                    ui.label(t("Positioning"));
                    ui.radio_value(&mut b.position, "center", t("Auto - Center to Center"))
                        .on_hover_text(t("Its middle on the project's origin, its lowest point on the level"));
                    ui.radio_value(&mut b.position, "shared", t("Auto - By Shared Coordinates")).on_hover_text(t(
                        "Its coordinates are the site's (a survey's): it goes where the active location puts them, turned to match",
                    ));
                    ui.add_enabled(b.position == "shared", Checkbox::new(&mut b.acquire, t("Acquire coordinates from it")))
                        .on_hover_text(t("The active location is set from the file's instead, so it lands on the project's origin"));
                }
                ui.add_space(4.0);
                ui.checkbox(&mut b.outliers, t("Drop outliers")).on_hover_text(t(
                    "Leave out spikes and holes: points far off their neighbours' heights with none of them at their own. What was left out is said afterwards.",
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
        if flat {
            let cad = b.cad;
            self.site.import = None;
            self.open_flat_contours(cad);
        } else if browse {
            let dialog = rfd::AsyncFileDialog::new().add_filter(t("Points"), &["csv", "txt", "xyz", "pts"]);
            self.ask_file(ctx, dialog, false, |app, path| {
                if let Some(b) = app.site.import.as_mut() {
                    b.path = path.display().to_string();
                }
            });
        } else if ok {
            self.toposolid_import();
        } else if close || r.should_close() {
            self.site.import = None;
        }
    }

    /// Runs `toposolid_import` for the box. A refusal stays in the box; what it made is selected.
    fn toposolid_import(&mut self) {
        let Some(b) = self.site.import.as_ref() else { return };
        let units = self.session.model.units;
        let fail = |app: &mut BimApp, e: String| {
            if let Some(b) = app.site.import.as_mut() {
                b.error = Some(e);
            }
        };
        let Some(level) = b.level else {
            return fail(self, t("Choose the level it goes on.").to_string());
        };
        let outliers = b.outliers;
        let mut p = json!({"level": level});
        match b.source {
            Source::File if b.path.trim().is_empty() => return fail(self, t("Choose the points file.").to_string()),
            Source::File => {
                p["file"] = json!(b.path.trim());
                p["order"] = json!(b.order);
                p["units"] = json!(b.units);
                p["position"] = json!(b.position);
                if b.position == "shared" && b.acquire {
                    p["acquire"] = json!(true);
                }
            }
            Source::Cad => {
                let Some(cad) = b.cad else { return fail(self, t("Choose the drawing.").to_string()) };
                p["import"] = json!(cad);
                let layers: Vec<&str> = b.layers.split(',').map(str::trim).filter(|l| !l.is_empty()).collect();
                if !layers.is_empty() {
                    p["layers"] = json!(layers);
                }
            }
        }
        match units.parse(&b.simplify) {
            Some(v) => p["simplify"] = json!(v),
            None => return fail(self, tf("Simplify within: `{}` is not a length", &[b.simplify.trim()])),
        }
        match number(&b.loops) {
            Some(v) => p["ignore_loops_under"] = json!(v),
            None => return fail(self, tf("Ignore loops under: `{}` is not a number", &[b.loops.trim()])),
        }
        if let Some(ty) = self.types.get("toposolid") {
            p["type"] = json!(ty);
        }
        if outliers {
            p["outliers"] = json!(true);
        }
        match self.run("toposolid_import", p) {
            Some(v) => {
                self.site.import = None;
                self.selection = v["id"].as_u64().into_iter().collect();
                // What Drop outliers left out: how many, and the first of them, each where it stood and how high.
                let dropped = v["outliers"]["dropped"].as_array().cloned().unwrap_or_default();
                if !dropped.is_empty() {
                    let units = self.session.model.units;
                    let one = |d: &Value| {
                        let mm = |v: &Value| units.length(v.as_f64().unwrap_or(0.0));
                        format!("({}, {}) {}", mm(&d["at"][0]), mm(&d["at"][1]), mm(&d["z"]))
                    };
                    let mut list: Vec<String> = dropped.iter().take(5).map(one).collect();
                    if dropped.len() > 5 {
                        list.push("…".into());
                    }
                    let text = tf("Left out {} outliers: {}", &[&dropped.len().to_string(), &list.join("; ")]);
                    self.status = Status { text, error: false, folders: Vec::new() };
                }
            }
            None => {
                let e = std::mem::take(&mut self.status).text;
                fail(self, e);
            }
        }
    }

    /// The Graded Region box opened on ground `id`: the phases after the one the ground was made in, the first
    /// that is not Demolition chosen (the proposed ground is new work), as `graded_region` defaults.
    pub(crate) fn open_graded_region(&mut self, id: Id) {
        let m = &self.session.model;
        let made = match m.elements.get(id) {
            Some(Element::Toposolid(t)) => t
                .params
                .get(bimcraft_core::phasing::CREATED)
                .and_then(Value::as_str)
                .and_then(|n| bimcraft_core::phasing::index(m, n))
                .unwrap_or(0),
            _ => return,
        };
        let phases: Vec<String> = m.phases.iter().skip(made + 1).cloned().collect();
        let demolition = m.language.word(msg!("Demolition"));
        let phase = self
            .session
            .phase
            .clone()
            .filter(|p| phases.contains(p))
            .or_else(|| phases.iter().find(|p| p.as_str() != demolition).cloned())
            .or_else(|| phases.first().cloned())
            .unwrap_or_default();
        self.site.graded = Some(GradedBox { id, phases, phase, error: None });
    }

    /// The Graded Region box: what the tool will do, said before it does it, and the phase the new ground is made in.
    fn graded_window(&mut self, ctx: &Context) {
        let Some(b) = self.site.graded.as_mut() else { return };
        let (mut ok, mut close) = (false, false);
        let r = Modal::new(UiId::unique("site-graded-region"), t("Graded Region")).icon(crate::icons::Icon::GradedRegion).width(520.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.add_space(6.0);
                ui.add(egui::Label::new(t("Use this to reshape the ground and see how much earth must be moved.")).wrap());
                ui.add_space(6.0);
                ui.label(RichText::new(t("What will happen")).strong());
                for line in [
                    msg!("1. The ground you selected stays as it is. It becomes the existing ground, and is marked as demolished in the phase below."),
                    msg!("2. A copy of it is made in that phase. The copy is the new ground. It is selected, ready for you to move its points."),
                    msg!("3. You reshape the copy only: move its points up or down, add points, add split lines."),
                    msg!("4. BIMCraft compares the two grounds. Cut is the earth to dig out; fill is the earth to bring in. You see both in Properties and in Terrain Analysis, and Terrain Analysis can colour the plan by Cut and Fill."),
                ] {
                    ui.add(egui::Label::new(t(line)).wrap());
                }
                ui.add_space(4.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(t("A view shows the ground of its own phase. If the plan still shows the old ground, set the view's Phase to the phase below."))
                            .color(pal().muted),
                    )
                    .wrap(),
                );
                ui.add_space(8.0);
                if b.phases.is_empty() {
                    let none = t("The project has no phase after the one this ground was made in. Add a phase in Manage > Phases first.");
                    ui.add(egui::Label::new(RichText::new(none).color(pal().error)).wrap());
                } else {
                    ui.horizontal(|ui| {
                        let l = ui.label(t("Phase of the new ground:"));
                        let c = egui::ComboBox::from_id_salt("site-graded-phase").selected_text(b.phase.clone()).width(220.0).show_ui(ui, |ui| {
                            for name in &b.phases {
                                ui.selectable_value(&mut b.phase, name.clone(), name);
                            }
                        });
                        c.response.labelled_by(l.id);
                    });
                }
                if let Some(e) = &b.error {
                    ui.add_space(6.0);
                    ui.add(egui::Label::new(RichText::new(e).color(pal().error)).wrap());
                }
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    close = ui.button(t("Cancel")).clicked();
                    ok = ui.add_enabled(!b.phases.is_empty(), egui::Button::new(t("Make Graded Region"))).clicked();
                });
            });
        });
        if ok {
            let Some(b) = self.site.graded.as_ref() else { return };
            let p = json!({"id": b.id, "phase": b.phase});
            match self.run("graded_region", p) {
                Some(made) => {
                    self.site.graded = None;
                    // The proposed ground selected, its points ready to be moved.
                    if let Ok(new) = serde_json::from_value::<Id>(made["id"].clone()) {
                        self.selection = vec![new];
                        self.set_tool(Tool::ModifySubElements);
                    }
                }
                None => {
                    let e = std::mem::take(&mut self.status).text;
                    if let Some(b) = self.site.graded.as_mut() {
                        b.error = Some(e);
                    }
                }
            }
        } else if close || r.should_close() {
            self.site.graded = None;
        }
    }

    fn simplify_window(&mut self, ctx: &Context) {
        let Some(b) = self.site.simplify.as_mut() else { return };
        let (mut ok, mut close) = (false, false);
        let r = Modal::new(UiId::unique("site-simplify"), t("Simplify Surface")).icon(crate::icons::Icon::Toposolid).width(380.0).show(
            ctx,
            |ui| {
                crate::popup::body(ui, |ui| {
                    ui.add_space(6.0);
                    Grid::new("site-simplify-grid").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                        let l = ui.label(t("Points to keep (%)"));
                        ui.add_sized([120.0, 20.0], TextEdit::singleline(&mut b.keep)).labelled_by(l.id);
                        ui.end_row();
                    });
                    ui.label(
                        RichText::new(t("The points that shape the top least go first; split lines and their ends stay."))
                            .color(pal().muted),
                    );
                    if let Some(e) = &b.error {
                        ui.add_space(6.0);
                        ui.label(RichText::new(e).color(pal().error));
                    }
                });
                crate::popup::footer(ui, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        close = ui.button(t("Cancel")).clicked();
                        ok = ui.button(t("OK")).clicked();
                    });
                });
            },
        );
        if ok {
            let Some(b) = self.site.simplify.as_ref() else { return };
            let id = b.id;
            let keep = number(&b.keep);
            let Some(keep) = keep else {
                let e = tf("Points to keep: `{}` is not a number", &[b.keep.trim()]);
                if let Some(b) = self.site.simplify.as_mut() {
                    b.error = Some(e);
                }
                return;
            };
            match self.run("simplify_toposolid", json!({"id": id, "keep": keep})) {
                Some(v) => {
                    self.site.simplify = None;
                    let (before, kept) = (v["points"].as_u64().unwrap_or(0), v["kept"].as_u64().unwrap_or(0));
                    self.status = Status {
                        text: tf("Kept {} of {} points.", &[&kept.to_string(), &before.to_string()]),
                        error: false,
                        folders: Vec::new(),
                    };
                }
                None => {
                    let e = std::mem::take(&mut self.status).text;
                    if let Some(b) = self.site.simplify.as_mut() {
                        b.error = Some(e);
                    }
                }
            }
        } else if close || r.should_close() {
            self.site.simplify = None;
        }
    }

    /// While Sub-Divide sketches: its offset on the Properties palette, what Finish gives the new sub-division's top over its
    /// toposolid's.
    /// The toposolids selected that have contour labels.
    pub(crate) fn labelled_toposolids(&self) -> Vec<Id> {
        let m = &self.session.model;
        let labelled = |id: &&Id| matches!(m.elements.get(**id), Some(Element::Toposolid(t)) if !t.labels.is_empty());
        self.selection.iter().filter(labelled).copied().collect()
    }

    /// Right-click > Remove Contour Labels: every label line of the toposolids selected, in one Undo step.
    pub(crate) fn remove_contour_labels(&mut self) {
        let params = self.labelled_toposolids().into_iter().map(|id| json!({"id": id, "clear": true})).collect();
        self.site.label_picked = None;
        self.run_all(msg!("Remove Contour Labels"), "label_contours", params);
    }

    pub(crate) fn subdivide_offset_field(&mut self, ui: &mut Ui) {
        if !matches!(self.sketch.as_ref().map(|s| s.of), Some(Of::Subdivide(_))) {
            return;
        }
        let units = self.session.model.units;
        let mut typed = None;
        Grid::new("subdivide-offset").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
            let l = ui.label(t("Sub-Divide Offset"));
            typed = self.field(ui, 0, "subdivide-offset", units.length(self.site.subdivide_offset), l.id, units.name());
            ui.end_row();
        });
        match typed.map(|text| if text.trim().is_empty() { Some(0.0) } else { units.parse(&text) }) {
            Some(Some(v)) if v.is_finite() => self.site.subdivide_offset = v,
            Some(_) => {
                self.status = Status { text: tf("Sub-Divide Offset: a length in {}", &[units.name()]), error: true, folders: Vec::new() };
            }
            None => {}
        }
    }

    /// What Finish gives `subdivide` for a sub-division of `host` sketched as `lines`: with Sub-Divide's offset.
    pub(crate) fn subdivide_params(&self, host: Id, lines: serde_json::Value) -> serde_json::Value {
        json!({"id": host, "sketch": lines, "offset": self.site.subdivide_offset})
    }

    /// Whether neither Create from Import's nor Simplify Surface's box is open.
    #[cfg(test)]
    pub(crate) fn site_box_closed(&self) -> bool {
        self.site.import.is_none() && self.site.simplify.is_none() && self.site.graded.is_none() && self.site.excavate.is_none()
    }

    /// The ground tools' boxes.
    pub(crate) fn toposolid_windows(&mut self, ctx: &Context) {
        self.import_window(ctx);
        self.simplify_window(ctx);
        self.graded_window(ctx);
        self.excavate_window(ctx);
    }
}
