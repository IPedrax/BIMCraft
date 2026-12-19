//! The Site tab's Landscape panel: Terrain Analysis, Scatter, Number and Step Walls. Each is a box over what is selected
//! that runs one command ([the site](../../../../docs/areas/site.md#landscape-tools)).

use bimcraft_core::model::{Element, Id, ParameterKind};
use bimcraft_core::units::Units;
use bimcraft_i18n::msg;
use egui::{Align, ComboBox, Context, Grid, Id as UiId, Layout, RichText, TextEdit, Ui};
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
    pub(crate) fn landscape_panel(&mut self, ui: &mut Ui) {
        let units = self.session.model.units;
        let grounds = self.selected_grounds();
        let walls = self.selected_walls();
        panel(ui, msg!("Landscape"), |ui| {
            let tip = msg!(
                "Terrain Analysis: how steep and how high the selected toposolids are, and the area in each band of slopes and heights"
            );
            let on = self.site.landscape.analysis.is_some();
            let r = ui.add_enabled_ui(!grounds.is_empty(), |ui| big_button(ui, Icon::TerrainAnalysis, "Terrain Analysis", on, tip)).inner;
            if r.on_disabled_hover_text(t("Select toposolids first")).clicked() {
                self.site.landscape.analysis =
                    Some(AnalysisBox { ids: grounds.clone(), slopes: String::new(), elevations: String::new(), result: None, error: None });
                self.analyse();
            }
            // The rest stacked three high, so the tab keeps every panel in sight.
            crate::stacked(ui, |ui| {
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
                        let family = families.keys().next().cloned().unwrap_or_default();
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
                let tip = msg!("Number: number the selected elements, in the order they were selected, into a project parameter");
                let on = self.site.landscape.number.is_some();
                let r = ui
                    .add_enabled_ui(!self.selection.is_empty(), |ui| crate::stacked_button(ui, Icon::NumberElements, "Number", on, tip))
                    .inner;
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
        if let Some(b) = self.site.landscape.analysis.as_mut() {
            b.error = result.is_none().then_some(said);
            if result.is_some() {
                b.result = result;
            }
        }
    }

    fn analysis_window(&mut self, ctx: &Context) {
        let units = self.session.model.units;
        let Some(b) = self.site.landscape.analysis.as_mut() else { return };
        let (mut again, mut close) = (false, false);
        let r = Modal::new(UiId::new("site-terrain-analysis"), t("Terrain Analysis")).width(460.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.add_space(6.0);
                Grid::new("site-analysis-breaks").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                    let l = ui.label(t("Slope breaks (%)"));
                    ui.add_sized([220.0, 20.0], TextEdit::singleline(&mut b.slopes).hint_text("5, 10, 25")).labelled_by(l.id);
                    ui.end_row();
                    let l = ui.label(tf("Height breaks ({})", &[units.name()]));
                    ui.add_sized([220.0, 20.0], TextEdit::singleline(&mut b.elevations)).labelled_by(l.id);
                    ui.end_row();
                });
                ui.label(RichText::new(t("Left blank, a handful of round bands that fit the ground.")).color(pal().muted));
                if let Some(e) = &b.error {
                    ui.add_space(6.0);
                    ui.label(RichText::new(e).color(pal().error));
                }
                if let Some(v) = &b.result {
                    let area = |m2: f64| {
                        let (a, unit) = units.area(m2 * 1e6);
                        format!("{a:.2} {unit}")
                    };
                    let high = |mm: f64| format!("{} {}", units.length(mm), units.name());
                    let pct = |x: f64| format!("{x} %");
                    let f = |v: &Value| v.as_f64().unwrap_or(0.0);
                    ui.add_space(8.0);
                    Grid::new("site-analysis-totals").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
                        for (label, value) in [
                            (msg!("Area in plan"), area(f(&v["area_m2"]))),
                            (msg!("Area on the slope"), area(f(&v["surface_m2"]))),
                            (msg!("Lowest"), high(f(&v["elevation"]["min"]))),
                            (msg!("Highest"), high(f(&v["elevation"]["max"]))),
                            (msg!("Mean height"), high(f(&v["elevation"]["mean"]))),
                            (msg!("Mean slope"), format!("{} ({}°)", pct(f(&v["slope"]["mean"])), f(&v["slope"]["mean_degrees"]))),
                            (msg!("Steepest slope"), pct(f(&v["slope"]["max"]))),
                        ] {
                            ui.label(t(label));
                            ui.label(value);
                            ui.end_row();
                        }
                    });
                    for (title, key, show) in [
                        (msg!("By slope"), "slope_bands", &pct as &dyn Fn(f64) -> String),
                        (msg!("By height"), "elevation_bands", &|mm: f64| units.length(mm)),
                    ] {
                        ui.add_space(8.0);
                        ui.label(RichText::new(t(title)).strong());
                        Grid::new(("site-analysis-bands", key)).num_columns(3).spacing([16.0, 4.0]).striped(true).show(ui, |ui| {
                            for row in v[key].as_array().into_iter().flatten() {
                                ui.label(band(row, &show));
                                ui.label(area(f(&row["area_m2"])));
                                ui.label(pct(f(&row["share"])));
                                ui.end_row();
                            }
                        });
                    }
                }
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    close = ui.button(t("Close")).clicked();
                    again = ui.button(t("Analyse")).clicked();
                });
            });
        });
        if again {
            self.analyse();
        } else if close || r.should_close() {
            self.site.landscape.analysis = None;
        }
    }

    fn scatter_window(&mut self, ctx: &Context) {
        let units = self.session.model.units;
        let families: Vec<(String, Vec<String>)> =
            self.session.model.families.iter().map(|(n, f)| (n.clone(), f.types.keys().cloned().collect())).collect();
        let Some(b) = self.site.landscape.scatter.as_mut() else { return };
        let (mut ok, mut close) = (false, false);
        let r = Modal::new(UiId::new("site-scatter"), t("Scatter")).width(420.0).show(ctx, |ui| {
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
        let r = Modal::new(UiId::new("site-number"), t("Number")).width(400.0).show(ctx, |ui| {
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
                    let c =
                        ComboBox::from_id_salt("site-number-parameter").selected_text(b.parameter.clone()).width(180.0).show_ui(ui, |ui| {
                            for n in &parameters {
                                ui.selectable_value(&mut b.parameter, n.clone(), n);
                            }
                        });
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
        let r = Modal::new(UiId::new("site-step-walls"), t("Step Walls")).width(420.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.add_space(6.0);
                Grid::new("site-step-grid").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                    field(ui, msg!("Top over the ground"), &mut b.height);
                    field(ui, msg!("Longest run"), &mut b.step);
                    field(ui, msg!("Round tops up to"), &mut b.round);
                    ui.label("");
                    ui.checkbox(&mut b.railing, t("A railing along each top"));
                    ui.end_row();
                    let l = ui.label(t("Bottom"));
                    ui.vertical(|ui| {
                        ui.radio_value(&mut b.straight, false, t("Stepped with the top")).labelled_by(l.id);
                        ui.radio_value(&mut b.straight, true, t("Straight, under the lowest ground")).labelled_by(l.id);
                    });
                    ui.end_row();
                    field(ui, msg!("Base under the ground"), &mut b.embed);
                    // A wall footing under a straight bottom, of a type the project has.
                    let l = ui.label(t("Wall footing"));
                    let shown = if b.footing.is_empty() { t("None").to_string() } else { b.footing.clone() };
                    ui.add_enabled_ui(b.straight, |ui| {
                        let c = ComboBox::from_id_salt("site-step-footing").selected_text(shown).width(200.0).show_ui(ui, |ui| {
                            ui.selectable_value(&mut b.footing, String::new(), t("None"));
                            for n in &footings {
                                ui.selectable_value(&mut b.footing, n.clone(), n);
                            }
                        });
                        c.response.labelled_by(l.id);
                    });
                    ui.end_row();
                });
                let note = tf(
                    "Lengths in {}. Each wall's top steps in level runs, each over the highest ground beside it; its bottom steps with them, or runs straight under its lowest ground, where a wall footing can go under it.",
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
                if let (true, false, Some(o)) = (b.straight, b.footing.is_empty(), p.as_object_mut()) {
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
