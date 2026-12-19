//! The Site tab's surface tools: Ground Height (a read-out under the cursor), Interpolate Point, Grade Between Points,
//! Floor from Toposolid and Shape by Topography, and the Analysis panel: the view's ground coloured by elevation, slope,
//! aspect or cut and fill, its bands edited in a box, and a legend placed with a click
//! ([the site](../../../../docs/areas/site.md#surface-tools)). Each runs a command.

use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Id};
use bimcraft_core::site::ground::Ground;
use bimcraft_i18n::msg;
use egui::{Align, Button, Context, Grid, Id as UiId, Layout, RichText, ScrollArea, TextEdit, Ui};
use serde_json::{Value, json};

use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::properties::number;
use crate::sketch::Of;
use crate::style::pal;
use crate::{BimApp, Icon, Status, Tool, panel, ribbon};

/// The kinds of analysis colours, as `graphics` names them and as the ribbon shows them.
const KINDS: [(&str, &str); 4] =
    [("elevation", msg!("Elevation")), ("slope", msg!("Slope")), ("aspect", msg!("Aspect")), ("cutfill", msg!("Cut and Fill"))];

/// A band as the Edit Bands box holds it: its ends as typed, and its colour.
struct Row {
    from: String,
    to: String,
    color: [u8; 3],
}

/// The Edit Bands box: the view, what is analysed, and the bands.
pub(crate) struct BandsBox {
    view: Id,
    kind: String,
    rows: Vec<Row>,
    /// What the ends are typed in: mm as lengths in the project's units, or plain numbers (percent, degrees).
    lengths: bool,
    error: Option<String>,
}

impl BimApp {
    /// The Site tab's Surface panel: Surface Tools, Analysis and Path, each a list under a small button, stacked so the
    /// tab keeps its other panels in sight.
    pub(crate) fn surface_panel(&mut self, ui: &mut Ui, ground: Option<Id>, selected: Option<(Id, bool)>) {
        let view = self.analysis_view();
        let now = self.analysis_kind();
        let floor = self.selected_shapeable().filter(|id| matches!(self.session.model.elements.get(*id), Some(Element::Floor(_))));
        panel(ui, msg!("Surface"), |ui| {
            crate::stacked(ui, |ui| {
                let on = matches!(self.tool, Tool::GroundHeight | Tool::InterpolatePoint(..) | Tool::Grade(..))
                    || matches!(self.sketch.as_ref().map(|s| s.of), Some(Of::FloorOnGround(_)));
                let tip = msg!(
                    "Surface Tools: read the ground's height, slope and aspect under the cursor, interpolate a point, grade between two points, or lay a floor on the ground"
                );
                let r = crate::stacked_button(ui, Icon::SlopeArrow, "Surface Tools", on, tip);
                ribbon::choices(ui, &r, false, |ui| {
                    if ui.button(t("Ground Height")).on_hover_text(t("The ground's height, slope and aspect under the cursor")).clicked() {
                        self.set_tool(Tool::GroundHeight);
                    }
                    let why = t("Select one toposolid first");
                    let pick = ui.add_enabled(ground.is_some(), Button::new(t("Interpolate Point"))).on_disabled_hover_text(why);
                    if pick.on_hover_text(t("Click two points of known height, then where a point goes on the line through them")).clicked()
                        && let Some(id) = ground
                    {
                        self.set_tool(Tool::InterpolatePoint(id, Vec::new()));
                    }
                    let pick = ui.add_enabled(ground.is_some(), Button::new(t("Grade Between Points"))).on_disabled_hover_text(why);
                    if pick.on_hover_text(t("Click two points: the ground between them is made one straight grade")).clicked()
                        && let Some(id) = ground
                    {
                        self.set_tool(Tool::Grade(id, None));
                    }
                    let pick = ui.add_enabled(ground.is_some(), Button::new(t("Floor from Toposolid"))).on_disabled_hover_text(why);
                    if pick.on_hover_text(t("Sketch a floor that lies on the selected toposolid's top")).clicked()
                        && let Some(id) = ground
                    {
                        self.start_sketch(Of::FloorOnGround(id), Vec::new());
                    }
                    let pick = ui
                        .add_enabled(floor.is_some(), Button::new(t("Shape by Topography")))
                        .on_disabled_hover_text(t("Select one floor first"));
                    if pick
                        .on_hover_text(t("Lay the selected floor on the toposolid under it, its points and split lines the ground's"))
                        .clicked()
                        && let Some(id) = floor
                    {
                        self.shape_by_topography(id);
                    }
                });
                let on = now.is_some() || self.site.bands.is_some() || self.tool == Tool::AnalysisLegend || self.flow_shown().any();
                let tip = msg!(
                    "Analysis: colour the ground in this view by elevation, slope, aspect, or what grading cuts and fills; edit the bands; place a legend; show where stormwater runs, what drains where, and what is wrong with it"
                );
                let r = ui.add_enabled_ui(view.is_some(), |ui| crate::stacked_button(ui, Icon::Theme, "Analysis", on, tip)).inner;
                let r = r.on_disabled_hover_text(t("Open a plan to colour the ground in"));
                ribbon::choices(ui, &r, false, |ui| {
                    for (key, name) in KINDS {
                        if ui.selectable_label(now.as_deref() == Some(key), t(name)).clicked()
                            && let Some(view) = view
                        {
                            // The kind chosen again turns it off; another keeps no bands of the last.
                            let analysis = if now.as_deref() == Some(key) { Value::Null } else { json!({"kind": key}) };
                            self.run("graphics", json!({"view": view, "surface_analysis": analysis}));
                        }
                    }
                    if ui.selectable_label(now.is_none(), t("None")).clicked()
                        && let Some(view) = view
                    {
                        self.run("graphics", json!({"view": view, "surface_analysis": null}));
                    }
                    ui.separator();
                    let why = t("Colour the ground first");
                    if ui.add_enabled(now.is_some(), Button::new(t("Edit Bands…"))).on_disabled_hover_text(why).clicked() {
                        self.open_bands();
                    }
                    if ui.add_enabled(now.is_some(), Button::new(t("Analysis Legend"))).on_disabled_hover_text(why).clicked() {
                        self.set_tool(Tool::AnalysisLegend);
                    }
                    self.stormwater_items(ui, view);
                });
                self.path_button(ui, ground, selected);
            });
        });
    }

    /// What the ground reads at `q`: its height, its slope and the way it falls, for a label beside the cursor.
    pub(crate) fn ground_reading(&self, q: P2) -> Option<String> {
        let m = &self.session.model;
        let (_, z, plane) = Ground::read(m, None).at(q)?;
        let slope = plane.g.0.hypot(plane.g.1);
        let mut said = vec![m.units.length(z), format!("{:.1} %", slope * 100.0)];
        if slope > 1e-9 {
            let bearing = (-plane.g.0).atan2(-plane.g.1).to_degrees();
            said.push(format!("{:.0}°", if bearing < 0.0 { bearing + 360.0 } else { bearing }));
        }
        Some(said.join("  ·  "))
    }

    /// Ground Height's click: the reading stays in the status bar.
    pub(crate) fn ground_height_click(&mut self, q: P2) {
        let text = match self.ground_reading(q) {
            Some(read) => tf("Ground: {} (height, slope, aspect)", &[&read]),
            None => t("No ground under that point.").to_string(),
        };
        self.status = Status { text, error: false, folders: Vec::new() };
    }

    /// Interpolate Point's click: two points of known height, then where the point goes.
    pub(crate) fn interpolate_click(&mut self, id: Id, mut picked: Vec<P2>, p: P2) {
        if picked.len() < 2 {
            if picked.iter().all(|q| q.dist(p) > bimcraft_core::model::TOL) {
                picked.push(p);
            }
            self.tool = Tool::InterpolatePoint(id, picked);
            return;
        }
        let from: Vec<[f64; 2]> = picked.iter().map(|q| [q.0, q.1]).collect();
        self.tool = Tool::InterpolatePoint(id, Vec::new());
        self.run("interpolate_point", json!({"id": id, "at": [p.0, p.1], "from": from}));
        self.selection = vec![id];
    }

    /// Grade Between Points' second click: the ground from `a` to `p` made one grade, at the Options Bar's slope when it
    /// has one, else between the heights the two ends have.
    pub(crate) fn grade_click(&mut self, id: Id, a: P2, p: P2) {
        self.tool = Tool::Grade(id, None);
        let mut q = json!({"id": id, "from": [a.0, a.1], "to_xy": [p.0, p.1]});
        let typed = self.site.grade_slope.trim().trim_end_matches('%').trim().to_string();
        if !typed.is_empty() {
            match number(&typed) {
                Some(v) => q["slope"] = json!(v),
                None => {
                    self.status = Status { text: tf("Slope: `{}` is not a number", &[&typed]), error: true, folders: Vec::new() };
                    return;
                }
            }
        }
        if let Some(r) = self.run("grade", q) {
            let grade = r["grade"].as_f64().unwrap_or(0.0);
            self.status = Status { text: tf("Graded at {} %", &[&format!("{grade:.2}")]), error: false, folders: Vec::new() };
        }
        self.selection = vec![id];
    }

    /// The Options Bar's fields of the surface tools: Grade Between Points' slope, Floor from Toposolid's offset.
    pub(crate) fn surface_options(&mut self, ui: &mut Ui) {
        if matches!(self.tool, Tool::Grade(..)) {
            let l = ui.label(t("Slope %:"));
            ui.add(TextEdit::singleline(&mut self.site.grade_slope).desired_width(60.0).hint_text(t("as it lies")))
                .labelled_by(l.id)
                .on_hover_text(t("The grade from the first point, percent, rising when positive; blank keeps the far end's height"));
        }
        if matches!(self.sketch.as_ref().map(|s| s.of), Some(Of::FloorOnGround(_))) {
            let units = self.session.model.units;
            let l = ui.label(t("Offset from Ground:"));
            ui.add(TextEdit::singleline(&mut self.site.floor_offset).desired_width(70.0).hint_text(units.name())).labelled_by(l.id);
        }
    }

    /// What Finish gives `floor_from_toposolid` for a floor sketched as `lines` over toposolid `ground`.
    pub(crate) fn floor_on_ground_params(&self, ground: Id, lines: Value) -> Value {
        let mut p = json!({"toposolid": ground, "sketch": lines});
        if let Some(v) = self.session.model.units.parse(self.site.floor_offset.trim()) {
            p["offset"] = json!(v);
        }
        if let Some(ty) = self.types.get("floor") {
            p["type"] = json!(ty);
        }
        p
    }

    /// Modify | Floors > Shape by Topography: the floor selected laid on the toposolid under it.
    pub(crate) fn shape_by_topography(&mut self, floor: Id) {
        let m = &self.session.model;
        let Ok(f) = m.shapeable(floor) else { return };
        let middle = bimcraft_core::geom::centroid(&f.boundary);
        // The ground under it: the toposolid whose outline holds its middle, else one that holds a corner of it.
        let holds = |t: &bimcraft_core::model::Toposolid, q: P2| bimcraft_core::geom::contains(&t.boundary, q);
        let grounds: Vec<(Id, &bimcraft_core::model::Toposolid)> = m
            .elements
            .iter()
            .filter_map(|(id, e)| match e {
                Element::Toposolid(t) if t.host.is_none() => Some((*id, t)),
                _ => None,
            })
            .collect();
        let under = grounds
            .iter()
            .find(|(_, t)| holds(t, middle))
            .or_else(|| grounds.iter().find(|(_, t)| f.boundary.iter().any(|q| holds(t, *q))))
            .map(|(id, _)| *id);
        let Some(ground) = under else {
            self.status = Status { text: t("No toposolid lies under this floor.").into(), error: true, folders: Vec::new() };
            return;
        };
        if let Some(r) = self.run("shape_by_topography", json!({"id": floor, "toposolid": ground})) {
            let points = r["points"].as_u64().unwrap_or(0).to_string();
            let mut text = tf("Laid on the ground with {} points", &[&points]);
            if let (Some(from), Some(to)) = (r["simplified"]["from"].as_u64(), r["simplified"]["to"].as_u64()) {
                text = tf("Laid on the ground: simplified from {} to {} points", &[&from.to_string(), &to.to_string()]);
            }
            self.status = Status { text, error: false, folders: Vec::new() };
            self.selection = vec![floor];
        }
    }

    /// The view analysis colours are set in: the plan on screen.
    fn analysis_view(&self) -> Option<Id> {
        self.plan_key()
    }

    /// The kind of analysis colours the view on screen has.
    pub(crate) fn analysis_kind(&self) -> Option<String> {
        let view = self.analysis_view()?;
        let g = bimcraft_core::graphics::graphics_of(&self.session.model, view)?;
        g.surface_analysis.as_ref().map(|a| a.kind.named().to_string())
    }

    /// Analysis Legend's click: the legend, its top left there.
    pub(crate) fn analysis_legend_click(&mut self, view: Id, p: P2) {
        self.tool = Tool::Modify;
        if let Some(made) = self.run("legend", json!({"view": view, "at": [p.0, p.1], "kind": "surface_analysis"})) {
            self.selection = made["id"].as_u64().into_iter().collect();
        }
    }

    /// The Edit Bands box opened on the view's bands as they are in force.
    pub(crate) fn open_bands(&mut self) {
        let Some(view) = self.analysis_view() else { return };
        let Some(v) = self.run("graphics", json!({"view": view})) else { return };
        let a = &v["surface_analysis"];
        let Some(kind) = a["kind"].as_str() else { return };
        let lengths = matches!(kind, "elevation" | "cutfill");
        let rows = self.band_rows(&a["shown"], lengths);
        self.site.bands = Some(BandsBox { view, kind: kind.to_string(), rows, lengths, error: None });
    }

    fn band_rows(&self, bands: &Value, lengths: bool) -> Vec<Row> {
        let units = self.session.model.units;
        let shown = |v: &Value| {
            let x = v.as_f64().unwrap_or(0.0);
            if lengths { units.length(x) } else { format!("{}", (x * 100.0).round() / 100.0) }
        };
        bands
            .as_array()
            .into_iter()
            .flatten()
            .map(|b| {
                let c = |i: usize| b["color"][i].as_u64().unwrap_or(128).min(255) as u8;
                Row { from: shown(&b["from"]), to: shown(&b["to"]), color: [c(0), c(1), c(2)] }
            })
            .collect()
    }

    fn bands_window(&mut self, ctx: &Context) {
        let units = self.session.model.units;
        let Some(b) = self.site.bands.as_mut() else { return };
        let (mut ok, mut close, mut auto, mut add) = (false, false, false, false);
        let mut remove = None;
        let title = KINDS.iter().find(|(k, _)| *k == b.kind).map_or("", |(_, n)| *n);
        let unit = match b.kind.as_str() {
            "slope" => "%".to_string(),
            "aspect" => "°".to_string(),
            _ => units.name().to_string(),
        };
        let r = Modal::new(UiId::new("site-analysis-bands"), t("Edit Bands")).width(420.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.add_space(6.0);
                ui.label(RichText::new(format!("{} ({unit})", t(title))).strong());
                ui.add_space(4.0);
                ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                    Grid::new("site-analysis-bands-grid").num_columns(4).spacing([10.0, 6.0]).show(ui, |ui| {
                        ui.label(RichText::new(t("From")).color(pal().muted));
                        ui.label(RichText::new(t("To")).color(pal().muted));
                        ui.label(RichText::new(t("Colour")).color(pal().muted));
                        ui.label("");
                        ui.end_row();
                        for (i, row) in b.rows.iter_mut().enumerate() {
                            ui.add_sized([110.0, 20.0], TextEdit::singleline(&mut row.from))
                                .on_hover_text(tf("Band {}: from", &[&(i + 1).to_string()]));
                            ui.add_sized([110.0, 20.0], TextEdit::singleline(&mut row.to))
                                .on_hover_text(tf("Band {}: to", &[&(i + 1).to_string()]));
                            ui.color_edit_button_srgb(&mut row.color);
                            if ui.small_button("−").on_hover_text(t("Remove this band")).clicked() {
                                remove = Some(i);
                            }
                            ui.end_row();
                        }
                    });
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    add = ui.button(t("Add")).on_hover_text(t("A band after the last, as wide as it")).clicked();
                    auto = ui.button(t("Auto")).on_hover_text(t("Bands made for the ground as it is: six over its range")).clicked();
                });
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
        if let Some(i) = remove {
            b.rows.remove(i);
        } else if add {
            let parse = |s: &str| if b.lengths { units.parse(s) } else { number(s) };
            let last = b.rows.last().map(|r| (parse(&r.from).unwrap_or(0.0), parse(&r.to).unwrap_or(0.0), r.color));
            let (from, to, color) = last.map_or((0.0, 1000.0, [128, 128, 128]), |(f, t, c)| (t, t + (t - f).abs().max(1.0), c));
            let shown = |x: f64| if b.lengths { units.length(x) } else { format!("{}", (x * 100.0).round() / 100.0) };
            b.rows.push(Row { from: shown(from), to: shown(to), color });
        } else if auto {
            // The bands made for the ground: the view's analysis with none of its own, read back.
            let (view, kind, lengths) = (b.view, b.kind.clone(), b.lengths);
            if let Some(v) = self.run("graphics", json!({"view": view, "surface_analysis": {"kind": kind}})) {
                let rows = self.band_rows(&v["surface_analysis"]["shown"], lengths);
                if let Some(b) = self.site.bands.as_mut() {
                    b.rows = rows;
                    b.error = None;
                }
            }
        } else if ok {
            self.apply_bands();
        } else if close || r.should_close() {
            self.site.bands = None;
        }
    }

    /// The box's bands given to the view. A refusal stays in the box.
    fn apply_bands(&mut self) {
        let units = self.session.model.units;
        let Some(b) = self.site.bands.as_ref() else { return };
        let parse = |s: &str| if b.lengths { units.parse(s.trim()) } else { number(s.trim()) };
        let mut bands = Vec::new();
        for (i, row) in b.rows.iter().enumerate() {
            let (Some(from), Some(to)) = (parse(&row.from), parse(&row.to)) else {
                let e = tf("Band {}: its ends are numbers", &[&(i + 1).to_string()]);
                if let Some(b) = self.site.bands.as_mut() {
                    b.error = Some(e);
                }
                return;
            };
            bands.push(json!({"from": from, "to": to, "color": row.color}));
        }
        let (view, kind) = (b.view, b.kind.clone());
        match self.run("graphics", json!({"view": view, "surface_analysis": {"kind": kind, "bands": bands}})) {
            Some(_) => self.site.bands = None,
            None => {
                let e = std::mem::take(&mut self.status).text;
                if let Some(b) = self.site.bands.as_mut() {
                    b.error = Some(e);
                }
            }
        }
    }

    /// The Edit Bands box's rows as typed (each from and to), where it is open.
    #[cfg(test)]
    pub(crate) fn bands_listed(&self) -> Option<Vec<(String, String)>> {
        self.site.bands.as_ref().map(|b| b.rows.iter().map(|r| (r.from.clone(), r.to.clone())).collect())
    }

    /// The Edit Bands box's error.
    #[cfg(test)]
    pub(crate) fn bands_error(&self) -> Option<String> {
        self.site.bands.as_ref().and_then(|b| b.error.clone())
    }

    pub(crate) fn surface_windows(&mut self, ctx: &Context) {
        self.bands_window(ctx);
    }
}
