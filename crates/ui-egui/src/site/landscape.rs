//! The Site tab's Landscape panel: Terrain Analysis, Scatter and Step Walls; and Annotate's Number. Each is a box over what is selected
//! that runs one command ([the site](../../../../docs/areas/site.md#landscape-tools)).

use bimcraft_core::model::{Element, Id, ParameterKind};
use bimcraft_core::units::Units;
use bimcraft_i18n::msg;
use egui::{Align, Button, ComboBox, Context, Grid, Id as UiId, Layout, RichText, TextEdit, Ui};
use serde_json::{Value, json};

use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::properties::number;
use crate::style::pal;
use crate::{BimApp, Icon, Status, big_button, panel};

/// The Terrain Analysis box: the toposolids read, the breaks typed, and what the last reading told.
pub(crate) struct AnalysisBox {
    ids: Vec<Id>,
    /// The breaks between slope bands, %, and between height bands, in the project's units; blank, bands of its own.
    slopes: String,
    elevations: String,
    result: Option<Value>,
    error: Option<String>,
    /// Cut and fill of each graded region among them: its name, and what `cut_fill` told of it.
    cut_fill: Vec<(String, Value)>,
}

/// What a click in the Terrain Analysis box asks for, done once the box is drawn.
enum Asked {
    Colour(Value),
    Flow(bimcraft_core::site::flow::Shown),
    Bands,
    Legend,
    Spacing,
    Catchments,
    Drainage,
}

/// The Scatter box: over which toposolid or sub-division, and what `scatter` takes.
pub(crate) struct ScatterBox {
    on: Id,
    family: String,
    type_name: String,
    random: bool,
    spacing: String,
    stagger: bool,
    /// How many a square metre, and the least distance between two.
    density: String,
    apart: String,
    inset: String,
    /// Each turned its own way, not all alike.
    turned: bool,
    seed: String,
    error: Option<String>,
}

/// The Number box: the elements, in the order they were selected, and what `number` takes.
pub(crate) struct NumberBox {
    ids: Vec<Id>,
    parameter: String,
    start: String,
    step: String,
    prefix: String,
    suffix: String,
    digits: String,
    error: Option<String>,
}

/// The Step Walls box: the walls to shape, and what `retaining_wall` takes.
pub(crate) struct StepBox {
    walls: Vec<Id>,
    height: String,
    step: String,
    embed: String,
    round: String,
    railing: bool,
    /// The bottom in one straight line under the lowest ground of each wall, not stepped with the top.
    straight: bool,
    /// The strip footing type put under a straight bottom; blank, none.
    footing: String,
    error: Option<String>,
}

/// The Landscape panel's boxes; one is open at a time.
#[derive(Default)]
pub(crate) struct Landscape {
    /// The family and type Scatter placed last, offered again.
    scattered: Option<(String, String)>,
    analysis: Option<AnalysisBox>,
    scatter: Option<ScatterBox>,
    number: Option<NumberBox>,
    step: Option<StepBox>,
}

/// The numbers typed in a list, apart by commas, semicolons or spaces; blank, none. An error naming what is no number.
fn list(text: &str, read: impl Fn(&str) -> Option<f64>) -> Result<Option<Vec<f64>>, String> {
    let words: Vec<&str> = text.split([',', ';', ' ']).map(str::trim).filter(|w| !w.is_empty()).collect();
    if words.is_empty() {
        return Ok(None);
    }
    words.iter().map(|w| read(w).ok_or_else(|| tf("`{}` is not a number", &[w]))).collect::<Result<Vec<f64>, String>>().map(Some)
}

/// A length typed in the project's units, mm; blank, `blank`.
fn length(units: Units, text: &str, what: &str, blank: Option<f64>) -> Result<f64, String> {
    match (text.trim().is_empty(), blank) {
        (true, Some(v)) => Ok(v),
        _ => units.parse(text).ok_or_else(|| tf("{}: a length in {}", &[t(what), units.name()])),
    }
}

/// A whole number typed; blank, `blank`.
fn whole(text: &str, what: &str, blank: Option<i64>) -> Result<i64, String> {
    match (text.trim().is_empty(), blank) {
        (true, Some(v)) => Ok(v),
        _ => text.trim().parse::<i64>().map_err(|_| tf("{}: `{}` is not a whole number", &[t(what), text.trim()])),
    }
}

/// A band's ends as a row reads them: `5 – 10`, `under 5`, `over 25`.
fn band(b: &Value, show: &impl Fn(f64) -> String) -> String {
    match (b["from"].as_f64(), b["to"].as_f64()) {
        (Some(a), Some(z)) => format!("{} – {}", show(a), show(z)),
        (None, Some(z)) => tf("under {}", &[&show(z)]),
        (Some(a), None) => tf("over {}", &[&show(a)]),
        (None, None) => t("all").to_string(),
    }
}

fn field(ui: &mut Ui, label: &str, value: &mut String) {
    let l = ui.label(t(label));
    ui.add_sized([140.0, 20.0], TextEdit::singleline(value)).labelled_by(l.id);
    ui.end_row();
}

impl BimApp {
    /// The toposolids selected, when nothing else is.
    fn selected_grounds(&self) -> Vec<Id> {
        let all = self.selection.iter().all(|id| matches!(self.session.model.elements.get(*id), Some(Element::Toposolid(_))));
        if all { self.selection.clone() } else { Vec::new() }
    }

    /// Site > Landscape: what a landscape plugin adds to the ground tools.
    pub(crate) fn landscape_panel(&mut self, ui: &mut Ui, ground: Option<Id>) {
        let units = self.session.model.units;
        let grounds = self.selected_grounds();
        let walls = self.selected_walls();
        panel(ui, msg!("Landscape"), |ui| {
            let tip = msg!(
                "Terrain Analysis: colour the ground in this view by height, slope, aspect or cut and fill, show where rain water runs, and read how steep and how high the ground is, with its cut and fill"
            );
            // Each stacked three or four high, so the tab keeps every panel in sight: Terrain Analysis with the planting tools, then
            // the rest.
            crate::stacked(ui, |ui| {
                self.terrain_analysis_button(ui, tip, true);
                self.planting_buttons(ui, ground);
            });
            crate::stacked(ui, |ui| {
                self.hedge_button(ui);
                self.season_button(ui);
                self.plants_in_3d_button(ui);
            });
            crate::stacked(ui, |ui| {
                self.creeper_button(ui);
                let tip = msg!(
                    "Scatter: components over the selected toposolid or sub-division, on a grid or at random, each standing on the ground"
                );
                let on = self.site.landscape.scatter.is_some();
                let one = (grounds.len() == 1).then(|| grounds.first().copied()).flatten();
                let r = ui.add_enabled_ui(one.is_some(), |ui| crate::stacked_button(ui, Icon::Scatter, "Scatter", on, tip)).inner;
                if r.on_disabled_hover_text(t("Select one toposolid first")).clicked()
                    && let Some(id) = one
                {
                    // What it placed last, while the project still has it; else the first family there is.
                    let families = &self.session.model.families;
                    let kept =
                        self.site.landscape.scattered.clone().filter(|(f, t)| families.get(f).is_some_and(|f| f.types.contains_key(t)));
                    let (family, type_name) = kept.unwrap_or_else(|| {
                        // A pipe's, a duct's, a tray's or a conduit's fitting or accessory is never scattered over the ground.
                        let family =
                            families.iter().find(|(_, f)| f.category.fitting_of().is_none()).map(|(n, _)| n.clone()).unwrap_or_default();
                        let type_name = families.get(&family).and_then(|f| f.types.keys().next().cloned()).unwrap_or_default();
                        (family, type_name)
                    });
                    self.site.landscape.scatter = Some(ScatterBox {
                        on: id,
                        family,
                        type_name,
                        random: false,
                        spacing: units.length(2000.0),
                        stagger: false,
                        density: "0.2".into(),
                        apart: units.length(1000.0),
                        inset: units.length(0.0),
                        turned: false,
                        seed: "1".into(),
                        error: None,
                    });
                }
                let tip =
                    msg!("Step Walls: shape the selected walls so their tops and bottoms step in level runs with the ground under them");
                let on = self.site.landscape.step.is_some();
                let r = ui.add_enabled_ui(!walls.is_empty(), |ui| crate::stacked_button(ui, Icon::StepWalls, "Step Walls", on, tip)).inner;
                if r.on_disabled_hover_text(t("Select walls over a toposolid first")).clicked() {
                    self.site.landscape.step = Some(StepBox {
                        walls: walls.clone(),
                        height: units.length(1000.0),
                        step: units.length(2000.0),
                        embed: units.length(0.0),
                        round: String::new(),
                        railing: false,
                        straight: false,
                        footing: String::new(),
                        error: None,
                    });
                }
            });
        });
    }

    /// Annotate > Tag > Number: the elements selected numbered, in the order they were selected.
    pub(crate) fn number_button(&mut self, ui: &mut Ui) {
        let tip = msg!("Number: number the selected elements, in the order they were selected, into a project parameter");
        let on = self.site.landscape.number.is_some();
        let r = ui.add_enabled_ui(!self.selection.is_empty(), |ui| big_button(ui, Icon::NumberElements, "Number", on, tip)).inner;
        if r.on_disabled_hover_text(t("Select the elements to number first, in order")).clicked() {
            let parameter = self.numbering_parameters().into_iter().next().unwrap_or_default();
            self.site.landscape.number = Some(NumberBox {
                ids: self.selection.clone(),
                parameter,
                start: "1".into(),
                step: "1".into(),
                prefix: String::new(),
                suffix: String::new(),
                digits: String::new(),
                error: None,
            });
        }
    }

    /// The Terrain Analysis button, on the Site tab and on Modify for a toposolid selected: lit while its box is open, or
    /// while the view on screen shows any of what the box turns on.
    /// Terrain Analysis: a big button, or (`small`) one of a stack.
    pub(crate) fn terrain_analysis_button(&mut self, ui: &mut Ui, tip: &str, small: bool) {
        let on = self.site.landscape.analysis.is_some()
            || self.analysis_kind().is_some()
            || self.site.bands.is_some()
            || self.tool == crate::Tool::AnalysisLegend
            || self.flow_shown().any();
        let r = if small {
            crate::stacked_button(ui, Icon::TerrainAnalysis, "Terrain Analysis", on, tip)
        } else {
            big_button(ui, Icon::TerrainAnalysis, "Terrain Analysis", on, tip)
        };
        if r.clicked() {
            self.open_terrain_analysis();
        }
    }

    /// Whether the Terrain Analysis box is open.
    #[cfg(test)]
    pub(crate) fn terrain_analysis_open(&self) -> bool {
        self.site.landscape.analysis.is_some()
    }

    /// The Terrain Analysis box opened on the toposolids selected, or on every ground of the project where none is.
    pub(crate) fn open_terrain_analysis(&mut self) {
        let mut ids = self.selected_grounds();
        if ids.is_empty() {
            let m = &self.session.model;
            ids = m.elements.iter().filter(|(_, e)| matches!(e, Element::Toposolid(t) if t.host.is_none())).map(|(id, _)| *id).collect();
        }
        self.site.landscape.analysis =
            Some(AnalysisBox { ids, slopes: String::new(), elevations: String::new(), result: None, error: None, cut_fill: Vec::new() });
        self.analyse();
    }

    /// The project parameters a number can go in: text, integer and number ones.
    fn numbering_parameters(&self) -> Vec<String> {
        let takes = |k: ParameterKind| matches!(k, ParameterKind::Text | ParameterKind::Integer | ParameterKind::Number);
        self.session.model.parameters.iter().filter(|(_, p)| takes(p.kind)).map(|(n, _)| n.clone()).collect()
    }

    /// Read the ground with the breaks typed, into the box.
    fn analyse(&mut self) {
        let units = self.session.model.units;
        let Some(b) = self.site.landscape.analysis.as_ref() else { return };
        let read = list(&b.slopes, number).and_then(|slopes| Ok((slopes, list(&b.elevations, |w| units.parse(w))?)));
        let (slopes, elevations) = match read {
            Ok(v) => v,
            Err(e) => {
                if let Some(b) = self.site.landscape.analysis.as_mut() {
                    b.error = Some(e);
                }
                return;
            }
        };
        if b.ids.is_empty() {
            return;
        }
        let ids = b.ids.clone();
        let mut p = json!({"ids": b.ids});
        if let Some(o) = p.as_object_mut() {
            if let Some(s) = slopes {
                o.insert("slopes".into(), json!(s));
            }
            if let Some(e) = elevations {
                o.insert("elevations".into(), json!(e));
            }
        }
        let result = self.run("terrain_analysis", p);
        let said = std::mem::take(&mut self.status).text;
        // What grading cuts and fills, for each graded region among them.
        let graded: Vec<(Id, String)> = ids
            .iter()
            .filter_map(|id| match self.session.model.elements.get(*id) {
                Some(Element::Toposolid(t)) if t.graded_from.is_some() => Some((*id, t.name.clone())),
                _ => None,
            })
            .collect();
        let cut_fill: Vec<(String, Value)> =
            graded.into_iter().filter_map(|(id, name)| Some((name, self.exec("cut_fill", &json!({"id": id})).ok()?))).collect();
        if let Some(b) = self.site.landscape.analysis.as_mut() {
            b.error = result.is_none().then_some(said);
            if result.is_some() {
                b.result = result;
            }
            b.cut_fill = cut_fill;
        }
    }

    /// The Terrain Analysis box: on the left what the plan on screen shows on the ground (its colours, the rain water), on
    /// the right the ground's numbers (how high, how steep, the area in each band, and what grading cuts and fills).
    fn analysis_window(&mut self, ctx: &Context) {
        let units = self.session.model.units;
        let Some(mut b) = self.site.landscape.analysis.take() else { return };
        let (view, kind, flow) = (self.analysis_view(), self.analysis_kind(), self.flow_shown());
        let mut asked: Option<Asked> = None;
        let (mut again, mut close) = (false, false);
        let r = Modal::new(UiId::unique("site-terrain-analysis"), t("Terrain Analysis")).icon(crate::icons::Icon::TerrainAnalysis).width(920.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.add_space(6.0);
                // The view's side takes a third, the numbers the rest: both as wide as the box leaves them.
                let gap = 2.0 * ui.spacing().item_spacing.x + 6.0;
                let left = (ui.available_width() * 0.34).clamp(240.0, 320.0);
                let right = (ui.available_width() - left - gap).max(280.0);
                let muted = |text: &str| egui::Label::new(RichText::new(text).color(pal().muted)).wrap();
                // The line between the two is drawn once both are laid out: a separator would stand as tall as the window.
                let mut divide = 0.0;
                let row = ui.horizontal_top(|ui| {
                    let first = ui.vertical(|ui| {
                        ui.set_width(left);
                        ui.label(RichText::new(t("Show in This View")).strong());
                        ui.add(muted(t(if view.is_some() {
                            msg!("These change how the ground looks in the plan that is open. They do not change the ground itself.")
                        } else {
                            msg!("Open a plan view to colour the ground or to show rain water.")
                        })));
                        ui.add_space(6.0);
                        ui.add_enabled_ui(view.is_some(), |ui| {
                            ui.label(t("Colour the ground by:"));
                            if ui.radio(kind.is_none(), t("None")).clicked() {
                                asked = Some(Asked::Colour(Value::Null));
                            }
                            for (key, name, tip) in super::surface::KINDS {
                                if ui.radio(kind.as_deref() == Some(key), t(name)).on_hover_text(t(tip)).clicked() {
                                    asked = Some(Asked::Colour(json!({"kind": key})));
                                }
                            }
                            ui.add_space(2.0);
                            ui.horizontal(|ui| {
                                let half = (left - ui.spacing().item_spacing.x) / 2.0;
                                let why = t("Colour the ground first");
                                let bands = ui.add_enabled(kind.is_some(), Button::new(t("Edit Bands…")).min_size(egui::vec2(half, 0.0)));
                                if bands.on_disabled_hover_text(why).on_hover_text(t("Change where each colour starts and ends")).clicked() {
                                    asked = Some(Asked::Bands);
                                }
                                let legend = ui.add_enabled(kind.is_some(), Button::new(t("Analysis Legend")).min_size(egui::vec2(half, 0.0)));
                                if legend.on_disabled_hover_text(why).on_hover_text(t("Click in the plan to place a legend of the colours")).clicked() {
                                    asked = Some(Asked::Legend);
                                }
                            });
                            ui.add_space(10.0);
                            ui.label(RichText::new(t("Rain Water")).strong());
                            let toggles = [
                                (msg!("Flow Arrows"), msg!("An arrow down the slope across the ground: where rain runs"), flow.arrows, 0),
                                (msg!("Valleys"), msg!("The edges water gathers along, a heavier line"), flow.valleys, 1),
                                (msg!("Sinks"), msg!("The low points water stays at, with the area that stands under water"), flow.sinks, 2),
                            ];
                            for (name, tip, mut on, which) in toggles {
                                if ui.checkbox(&mut on, t(name)).on_hover_text(t(tip)).changed() {
                                    let mut shown = flow;
                                    match which {
                                        0 => shown.arrows = on,
                                        1 => shown.valleys = on,
                                        _ => shown.sinks = on,
                                    }
                                    asked = Some(Asked::Flow(shown));
                                }
                            }
                            ui.add_space(2.0);
                            let wide = |ui: &mut Ui, label: &str, tip: &str| {
                                ui.add(Button::new(t(label)).min_size(egui::vec2(left, 0.0))).on_hover_text(t(tip)).clicked()
                            };
                            if wide(ui, msg!("Flow Spacing…"), msg!("How far apart the flow arrows are")) {
                                asked = Some(Asked::Spacing);
                            }
                            let tip = msg!("The ground that drains to each drain, low point and edge, and the water a storm sends there");
                            if wide(ui, msg!("Catchments…"), tip) {
                                asked = Some(Asked::Catchments);
                            }
                            if wide(ui, msg!("Drainage Check…"), msg!("Ponding, water running at a wall, and paving too flat to drain")) {
                                asked = Some(Asked::Drainage);
                            }
                        });
                    });
                    divide = first.response.rect.right() + gap / 2.0;
                    ui.add_space(gap - ui.spacing().item_spacing.x);
                    ui.vertical(|ui| {
                        ui.set_width(right);
                        ui.label(RichText::new(t("Numbers of the Ground")).strong());
                        if b.ids.is_empty() {
                            ui.add(muted(t("There is no toposolid yet. Make one with Site > Toposolid.")));
                            return;
                        }
                        ui.add(muted(&tf("Read from {} toposolid(s): the ones selected, or all of them when none is selected.", &[&b.ids.len().to_string()])));
                        ui.add_space(4.0);
                        let label_width = 150.0;
                        let field = [(right - label_width - 16.0).max(120.0), 20.0];
                        Grid::new("site-analysis-breaks").num_columns(2).min_col_width(label_width).spacing([12.0, 6.0]).show(ui, |ui| {
                            let l = ui.label(t("Slope breaks (%)"));
                            ui.add_sized(field, TextEdit::singleline(&mut b.slopes).hint_text("5, 10, 25")).labelled_by(l.id);
                            ui.end_row();
                            let l = ui.label(tf("Height breaks ({})", &[units.name()]));
                            ui.add_sized(field, TextEdit::singleline(&mut b.elevations)).labelled_by(l.id);
                            ui.end_row();
                        });
                        ui.add(muted(t("Type the limits between bands, or leave blank for round bands that fit the ground. Then press Analyse.")));
                        if let Some(e) = &b.error {
                            ui.add_space(6.0);
                            ui.label(RichText::new(e).color(pal().error));
                        }
                        let area = |m2: f64| {
                            let (a, unit) = units.area(m2 * 1e6);
                            format!("{a:.2} {unit}")
                        };
                        let volume = |m3: f64| {
                            let (v, unit) = units.volume(m3 * 1e9);
                            format!("{v:.2} {unit}")
                        };
                        let pct = |x: f64| format!("{x} %");
                        let f = |v: &Value| v.as_f64().unwrap_or(0.0);
                        if let Some(v) = &b.result {
                            let high = |mm: f64| format!("{} {}", units.length(mm), units.name());
                            ui.add_space(8.0);
                            // Two pairs to a row, so the totals fill the column.
                            let totals = [
                                (msg!("Area in plan"), area(f(&v["area_m2"]))),
                                (msg!("Area on the slope"), area(f(&v["surface_m2"]))),
                                (msg!("Lowest"), high(f(&v["elevation"]["min"]))),
                                (msg!("Highest"), high(f(&v["elevation"]["max"]))),
                                (msg!("Mean height"), high(f(&v["elevation"]["mean"]))),
                                (msg!("Mean slope"), format!("{} ({}°)", pct(f(&v["slope"]["mean"])), f(&v["slope"]["mean_degrees"]))),
                                (msg!("Steepest slope"), pct(f(&v["slope"]["max"]))),
                            ];
                            let quarter = (right - 3.0 * 12.0) / 4.0;
                            Grid::new("site-analysis-totals").num_columns(4).min_col_width(quarter).spacing([12.0, 4.0]).show(ui, |ui| {
                                for pair in totals.chunks(2) {
                                    for (label, value) in pair {
                                        ui.label(RichText::new(t(label)).color(pal().muted));
                                        ui.label(value);
                                    }
                                    ui.end_row();
                                }
                            });
                            ui.add_space(8.0);
                            // The two tables of bands side by side, each half the column.
                            ui.columns(2, |cols| {
                                type Shown<'a> = &'a dyn Fn(f64) -> String;
                                let tables: [(&str, &str, Shown); 2] = [
                                    (msg!("By slope"), "slope_bands", &pct),
                                    (msg!("By height"), "elevation_bands", &|mm: f64| units.length(mm)),
                                ];
                                for (ui, (title, key, show)) in cols.iter_mut().zip(tables) {
                                    ui.label(RichText::new(t(title)).strong());
                                    let third = (ui.available_width() - 2.0 * 12.0) / 3.0;
                                    Grid::new(("site-analysis-bands", key)).num_columns(3).min_col_width(third).spacing([12.0, 4.0]).striped(true).show(
                                        ui,
                                        |ui| {
                                            for row in v[key].as_array().into_iter().flatten() {
                                                ui.label(band(row, &show));
                                                ui.label(area(f(&row["area_m2"])));
                                                ui.label(pct(f(&row["share"])));
                                                ui.end_row();
                                            }
                                        },
                                    );
                                }
                            });
                        }
                        // What grading takes away and brings, for each graded region read.
                        ui.add_space(10.0);
                        ui.label(RichText::new(t("Cut and Fill")).strong());
                        if b.cut_fill.is_empty() {
                            ui.add(muted(t(
                                "None of these is a graded region. Graded Region makes a copy of the ground for you to reshape; the earth to dig out (cut) and to bring in (fill) is then shown here.",
                            )));
                        } else {
                            let fifth = (right - 4.0 * 12.0) / 5.0;
                            Grid::new("site-analysis-cutfill").num_columns(5).min_col_width(fifth).spacing([12.0, 4.0]).striped(true).show(ui, |ui| {
                                for head in [msg!("Graded region"), msg!("Cut"), msg!("Fill"), msg!("Net"), msg!("Area graded")] {
                                    ui.label(RichText::new(t(head)).color(pal().muted));
                                }
                                ui.end_row();
                                for (name, v) in &b.cut_fill {
                                    ui.label(name);
                                    ui.label(volume(f(&v["cut_m3"])));
                                    ui.label(volume(f(&v["fill_m3"])));
                                    ui.label(volume(f(&v["net_m3"])));
                                    ui.label(area(f(&v["area_m2"])));
                                    ui.end_row();
                                }
                            });
                            ui.add(muted(t("Cut is earth dug out, fill is earth brought in; net is fill less cut, so a minus means earth to take away.")));
                        }
                    });
                });
                ui.painter().vline(divide, row.response.rect.y_range(), ui.visuals().widgets.noninteractive.bg_stroke);
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    close = ui.button(t("Close")).clicked();
                    again = ui.add_enabled(!b.ids.is_empty(), Button::new(t("Analyse"))).clicked();
                });
            });
        });
        let closing = close || r.should_close();
        // The box stays while the view's switches are flipped; a tool or another box takes its place.
        let stays = matches!(asked, None | Some(Asked::Colour(_) | Asked::Flow(_))) && !closing;
        if stays {
            self.site.landscape.analysis = Some(b);
        }
        match (asked, view) {
            (Some(Asked::Colour(analysis)), Some(view)) => {
                self.run("graphics", json!({"view": view, "surface_analysis": analysis}));
            }
            (Some(Asked::Flow(shown)), Some(view)) => self.set_flow(view, shown),
            (Some(Asked::Bands), _) => self.open_bands(),
            (Some(Asked::Legend), _) => self.set_tool(crate::Tool::AnalysisLegend),
            (Some(Asked::Spacing), Some(view)) => self.open_flow_spacing(view),
            (Some(Asked::Catchments), _) => self.open_catchments(),
            (Some(Asked::Drainage), _) => self.open_drainage_check(),
            _ => {}
        }
        if again && stays {
            self.analyse();
        }
    }

    fn scatter_window(&mut self, ctx: &Context) {
        let units = self.session.model.units;
        let families: Vec<(String, Vec<String>)> =
            // A run's fittings and accessories are placed on runs, never scattered over the ground.
            self.session.model.families.iter().filter(|(_, f)| f.category.fitting_of().is_none()).map(|(n, f)| (n.clone(), f.types.keys().cloned().collect())).collect();
        let Some(b) = self.site.landscape.scatter.as_mut() else { return };
        let (mut ok, mut close) = (false, false);
        let r = Modal::new(UiId::unique("site-scatter"), t("Scatter")).icon(crate::icons::Icon::Scatter).width(420.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.add_space(6.0);
                Grid::new("site-scatter-what").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                    let l = ui.label(t("Family"));
                    let before = b.family.clone();
                    let c = ComboBox::from_id_salt("site-scatter-family").selected_text(b.family.clone()).width(200.0).show_ui(ui, |ui| {
                        for (n, _) in &families {
                            ui.selectable_value(&mut b.family, n.clone(), n);
                        }
                    });
                    c.response.labelled_by(l.id);
                    ui.end_row();
                    let types = families.iter().find(|(n, _)| *n == b.family).map(|(_, ts)| ts.as_slice()).unwrap_or(&[]);
                    if b.family != before || !types.contains(&b.type_name) {
                        b.type_name = types.first().cloned().unwrap_or_default();
                    }
                    let l = ui.label(t("Type"));
                    let c = ComboBox::from_id_salt("site-scatter-type").selected_text(b.type_name.clone()).width(200.0).show_ui(ui, |ui| {
                        for n in types {
                            ui.selectable_value(&mut b.type_name, n.clone(), n);
                        }
                    });
                    c.response.labelled_by(l.id);
                    ui.end_row();
                });
                ui.add_space(6.0);
                ui.radio_value(&mut b.random, false, t("On a grid"));
                ui.radio_value(&mut b.random, true, t("At random"));
                ui.add_space(6.0);
                Grid::new("site-scatter-how").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                    if b.random {
                        field(ui, msg!("How many a square metre"), &mut b.density);
                        field(ui, msg!("Least distance apart"), &mut b.apart);
                        field(ui, msg!("Seed"), &mut b.seed);
                    } else {
                        field(ui, msg!("Spacing"), &mut b.spacing);
                        ui.label("");
                        ui.checkbox(&mut b.stagger, t("Every other row shifted half a place"));
                        ui.end_row();
                    }
                    field(ui, msg!("In from the edge"), &mut b.inset);
                    ui.label("");
                    ui.checkbox(&mut b.turned, t("Each turned its own way"));
                    ui.end_row();
                });
                let note = tf("Lengths in {}. Each stands on the ground under it; together they are one model group.", &[units.name()]);
                ui.label(RichText::new(note).color(pal().muted));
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
        });
        if ok {
            let Some(b) = self.site.landscape.scatter.as_ref() else { return };
            let params = (|| -> Result<Value, String> {
                let mut kind = json!({"family": b.family});
                if let (false, Some(k)) = (b.type_name.is_empty(), kind.as_object_mut()) {
                    k.insert("type".into(), json!(b.type_name));
                }
                let inset = length(units, &b.inset, msg!("In from the edge"), Some(0.0))?;
                let mut p = json!({"families": [kind], "host": b.on, "inset": inset});
                let Some(o) = p.as_object_mut() else { return Ok(p) };
                if b.random {
                    let density = number(b.density.trim())
                        .ok_or_else(|| tf("{}: `{}` is not a number", &[t(msg!("How many a square metre")), b.density.trim()]))?;
                    o.insert("density".into(), json!(density));
                    o.insert("min_spacing".into(), json!(length(units, &b.apart, msg!("Least distance apart"), Some(0.0))?));
                    o.insert("seed".into(), json!(whole(&b.seed, msg!("Seed"), Some(1))?));
                } else {
                    o.insert("pattern".into(), json!("grid"));
                    o.insert("spacing".into(), json!(length(units, &b.spacing, msg!("Spacing"), None)?));
                    o.insert("stagger".into(), json!(b.stagger));
                }
                if b.turned {
                    o.insert("rotate".into(), json!("random"));
                }
                Ok(p)
            })();
            let made = params.and_then(|p| self.run("scatter", p).ok_or_else(|| std::mem::take(&mut self.status).text));
            match made {
                Ok(v) => {
                    if let Some(b) = self.site.landscape.scatter.take() {
                        self.site.landscape.scattered = Some((b.family, b.type_name));
                    }
                    // They are one model group: it is what stays selected.
                    self.selection = serde_json::from_value(v["group"].clone()).into_iter().collect();
                    let n = v["count"].as_u64().unwrap_or(0).to_string();
                    let name = v["group_name"].as_str().unwrap_or_default();
                    self.status = Status { text: tf("Placed {} components in group {}.", &[&n, name]), error: false, folders: Vec::new() };
                }
                Err(e) => {
                    if let Some(b) = self.site.landscape.scatter.as_mut() {
                        b.error = Some(e);
                    }
                }
            }
        } else if close || r.should_close() {
            self.site.landscape.scatter = None;
        }
    }

    fn number_window(&mut self, ctx: &Context) {
        let parameters = self.numbering_parameters();
        let Some(b) = self.site.landscape.number.as_mut() else { return };
        let (mut ok, mut close) = (false, false);
        let r =
            Modal::new(UiId::unique("site-number"), t("Number")).icon(crate::icons::Icon::NumberElements).width(400.0).show(ctx, |ui| {
                crate::popup::body(ui, |ui| {
                    ui.add_space(6.0);
                    ui.label(tf("{} elements, numbered in the order they were selected.", &[&b.ids.len().to_string()]));
                    ui.add_space(6.0);
                    if parameters.is_empty() {
                        let none =
                            t("The project has no text or number parameter to number into: make one in Manage > Project Parameters first.");
                        ui.label(RichText::new(none).color(pal().error));
                    }
                    Grid::new("site-number-grid").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                        let l = ui.label(t("Parameter"));
                        let c = ComboBox::from_id_salt("site-number-parameter").selected_text(b.parameter.clone()).width(180.0).show_ui(
                            ui,
                            |ui| {
                                for n in &parameters {
                                    ui.selectable_value(&mut b.parameter, n.clone(), n);
                                }
                            },
                        );
                        c.response.labelled_by(l.id);
                        ui.end_row();
                        field(ui, msg!("Start at"), &mut b.start);
                        field(ui, msg!("Step by"), &mut b.step);
                        field(ui, msg!("Prefix"), &mut b.prefix);
                        field(ui, msg!("Suffix"), &mut b.suffix);
                        field(ui, msg!("Digits"), &mut b.digits);
                    });
                    ui.label(
                        RichText::new(t("Digits pads a number with zeros: 3 writes 001. Prefix, suffix and digits need a text parameter."))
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
                        ok = ui.add_enabled(!parameters.is_empty(), egui::Button::new(t("OK"))).clicked();
                    });
                });
            });
        if ok {
            let Some(b) = self.site.landscape.number.as_ref() else { return };
            let params = (|| -> Result<Value, String> {
                let mut p = json!({
                    "ids": b.ids,
                    "parameter": b.parameter,
                    "start": whole(&b.start, msg!("Start at"), Some(1))?,
                    "step": whole(&b.step, msg!("Step by"), Some(1))?,
                });
                let Some(o) = p.as_object_mut() else { return Ok(p) };
                for (key, text) in [("prefix", &b.prefix), ("suffix", &b.suffix)] {
                    if !text.is_empty() {
                        o.insert(key.into(), json!(text));
                    }
                }
                if !b.digits.trim().is_empty() {
                    o.insert("digits".into(), json!(whole(&b.digits, msg!("Digits"), None)?));
                }
                Ok(p)
            })();
            let made = params.and_then(|p| self.run("number", p).ok_or_else(|| std::mem::take(&mut self.status).text));
            match made {
                Ok(v) => {
                    self.site.landscape.number = None;
                    let n = v["count"].as_u64().unwrap_or(0).to_string();
                    self.status = Status { text: tf("Numbered {} elements.", &[&n]), error: false, folders: Vec::new() };
                }
                Err(e) => {
                    if let Some(b) = self.site.landscape.number.as_mut() {
                        b.error = Some(e);
                    }
                }
            }
        } else if close || r.should_close() {
            self.site.landscape.number = None;
        }
    }

    fn step_window(&mut self, ctx: &Context) {
        let units = self.session.model.units;
        let footings: Vec<String> =
            self.session.model.types.runs.get("stripfooting").map(|t| t.keys().cloned().collect()).unwrap_or_default();
        let Some(b) = self.site.landscape.step.as_mut() else { return };
        let (mut ok, mut close) = (false, false);
        let r = Modal::new(UiId::unique("site-step-walls"), t("Step Walls")).icon(crate::icons::Icon::StepWalls).width(420.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.add_space(6.0);
                Grid::new("site-step-grid").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                    field(ui, msg!("Top over the ground"), &mut b.height);
                    field(ui, msg!("Longest run"), &mut b.step);
                    field(ui, msg!("Round tops up to"), &mut b.round);
                    ui.label("");
                    ui.checkbox(&mut b.railing, t("A railing along each top"));
                    ui.end_row();
                    ui.label(t("Bottom"));
                    ui.vertical(|ui| {
                        ui.radio_value(&mut b.straight, false, t("Stepped with the top"));
                        ui.radio_value(&mut b.straight, true, t("Straight, under the lowest ground"));
                    });
                    ui.end_row();
                    field(ui, msg!("Base under the ground"), &mut b.embed);
                    // A wall footing of a type the project has: under a straight bottom one, under a stepped one each run's.
                    let l = ui.label(t("Wall footing"));
                    let shown = if b.footing.is_empty() { t("None").to_string() } else { b.footing.clone() };
                    let c = ComboBox::from_id_salt("site-step-footing").selected_text(shown).width(200.0).show_ui(ui, |ui| {
                        ui.selectable_value(&mut b.footing, String::new(), t("None"));
                        for n in &footings {
                            ui.selectable_value(&mut b.footing, n.clone(), n);
                        }
                    });
                    c.response.labelled_by(l.id);
                    ui.end_row();
                });
                let note = tf(
                    "Lengths in {}. Each wall's top steps in level runs, each over the highest ground beside it; its bottom steps with them, or runs straight under its lowest ground. A wall footing goes under a straight bottom, or under each level run of a stepped one.",
                    &[units.name()],
                );
                ui.label(RichText::new(note).color(pal().muted));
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
        });
        if ok {
            let Some(b) = self.site.landscape.step.as_ref() else { return };
            let params = (|| -> Result<Value, String> {
                let mut p = json!({
                    "walls": b.walls,
                    "top_offset": length(units, &b.height, msg!("Top over the ground"), None)?,
                    "step": length(units, &b.step, msg!("Longest run"), Some(2000.0))?,
                    "bottom": if b.straight { "straight" } else { "stepped" },
                    "embed": length(units, &b.embed, msg!("Base under the ground"), Some(0.0))?,
                    "round": length(units, &b.round, msg!("Round tops up to"), Some(0.0))?,
                    "railing": b.railing,
                });
                if let (false, Some(o)) = (b.footing.is_empty(), p.as_object_mut()) {
                    o.insert("footing".into(), json!(b.footing));
                }
                Ok(p)
            })();
            let made = params.and_then(|p| self.run("retaining_wall", p).ok_or_else(|| std::mem::take(&mut self.status).text));
            match made {
                Ok(v) => {
                    self.site.landscape.step = None;
                    self.selection =
                        v["walls"].as_array().into_iter().flatten().filter_map(|id| serde_json::from_value(id.clone()).ok()).collect();
                    let n = v["runs"].as_array().map_or(0, Vec::len).to_string();
                    self.status = Status { text: tf("Stepped the walls in {} runs.", &[&n]), error: false, folders: Vec::new() };
                }
                Err(e) => {
                    if let Some(b) = self.site.landscape.step.as_mut() {
                        b.error = Some(e);
                    }
                }
            }
        } else if close || r.should_close() {
            self.site.landscape.step = None;
        }
    }

    /// The Landscape panel's boxes.
    pub(crate) fn landscape_windows(&mut self, ctx: &Context) {
        self.analysis_window(ctx);
        self.scatter_window(ctx);
        self.number_window(ctx);
        self.step_window(ctx);
    }
}
