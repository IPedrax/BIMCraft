//! The Site tab's stormwater, in the Analysis list: Flow Arrows, Valleys and Sinks drawn in the plan on screen and how
//! far apart the arrows are, Catchments (what ground drains to each outfall, and the water it sends there) and Drainage
//! Check (ponding, water running at a wall, paving too flat), each warning shown in the plan
//! ([the site](../../../../docs/areas/site.md#stormwater)). Each runs a command.

use bimcraft_core::geom::P2;
use bimcraft_core::model::Id;
use bimcraft_core::site::flow::Shown;
use bimcraft_i18n::msg;
use egui::{Align, Button, ComboBox, Context, Grid, Id as UiId, Layout, RichText, ScrollArea, TextEdit, Ui};
use serde_json::{Value, json};

use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::properties::number;
use crate::style::pal;
use crate::{BimApp, Sheet};

/// Which end of the code's range a runoff coefficient is taken from, as `catchments` names them and as the box shows them.
const PICKS: [(&str, &str); 3] = [("high", msg!("High (peak flow)")), ("mid", msg!("Middle")), ("low", msg!("Low"))];

/// One of the Analysis list's flow items: its name, its tip, whether it is on, and what a click changes.
type Toggle = (&'static str, &'static str, bool, fn(&mut Shown));

/// The Flow Spacing box: the view, and the spacing as typed (blank: by the view's scale).
pub(crate) struct SpacingBox {
    view: Id,
    pub(crate) text: String,
    error: Option<String>,
}

/// An outfall as the Catchments box lists it.
pub(crate) struct OutfallRow {
    pub(crate) kind: String,
    pub(crate) area: f64,
    pub(crate) c: f64,
    pub(crate) flow: f64,
    at: P2,
    id: Option<Id>,
}

/// The Catchments box.
#[derive(Default)]
pub(crate) struct CatchmentsBox {
    /// The rain, mm/h, as typed; blank, the project's site's or the code's.
    pub(crate) rainfall: String,
    pick: usize,
    pub(crate) rows: Vec<OutfallRow>,
    /// The rain the rows were worked out with, and where it came from.
    said: String,
    pub(crate) error: Option<String>,
}

/// A warning as the Drainage Check box lists it.
pub(crate) struct Warning {
    pub(crate) kind: String,
    pub(crate) message: String,
    at: P2,
    ids: Vec<Id>,
}

/// The Drainage Check box.
#[derive(Default)]
pub(crate) struct DrainageBox {
    /// How much standing water is let be, m², as typed.
    pub(crate) tolerance: String,
    pub(crate) warnings: Vec<Warning>,
    pub(crate) error: Option<String>,
}

fn point(v: &Value) -> P2 {
    P2(v[0].as_f64().unwrap_or(0.0), v[1].as_f64().unwrap_or(0.0))
}

impl BimApp {
    /// What of the flow the plan on screen draws.
    pub(crate) fn flow_shown(&self) -> Shown {
        self.plan_key().and_then(|v| bimcraft_core::graphics::graphics_of(&self.session.model, v)).and_then(|g| g.flow).unwrap_or_default()
    }

    fn set_flow(&mut self, view: Id, shown: Shown) {
        self.run("graphics", json!({"view": view, "flow": shown}));
    }

    /// The Analysis list's stormwater items: what the view draws of the flow, and the two reports.
    pub(crate) fn stormwater_items(&mut self, ui: &mut Ui, view: Option<Id>) {
        let now = self.flow_shown();
        ui.separator();
        let toggles: [Toggle; 3] = [
            (msg!("Flow Arrows"), msg!("An arrow down the slope across the ground: where rain runs"), now.arrows, |s| s.arrows = !s.arrows),
            (msg!("Valleys"), msg!("The edges water gathers along, a heavier line"), now.valleys, |s| s.valleys = !s.valleys),
            (msg!("Sinks"), msg!("The low points water stays at, with the area that stands under water"), now.sinks, |s| {
                s.sinks = !s.sinks
            }),
        ];
        for (name, tip, on, flip) in toggles {
            if ui.selectable_label(on, t(name)).on_hover_text(t(tip)).clicked()
                && let Some(view) = view
            {
                let mut shown = now;
                flip(&mut shown);
                self.set_flow(view, shown);
            }
        }
        if ui.button(t("Flow Spacing…")).on_hover_text(t("How far apart the flow arrows are")).clicked()
            && let Some(view) = view
        {
            let text = now.spacing.map_or_else(String::new, |s| self.session.model.units.length(s));
            self.site.flow_spacing = Some(SpacingBox { view, text, error: None });
        }
        ui.separator();
        if ui
            .button(t("Catchments…"))
            .on_hover_text(t("The ground that drains to each drain, low point and edge, and the water a storm sends there"))
            .clicked()
        {
            self.open_catchments();
        }
        if ui.button(t("Drainage Check…")).on_hover_text(t("Ponding, water running at a wall, and paving too flat to drain")).clicked() {
            self.open_drainage_check();
        }
    }

    /// The Catchments box opened and worked out.
    pub(crate) fn open_catchments(&mut self) {
        self.site.catchments = Some(CatchmentsBox::default());
        self.work_out_catchments();
    }

    fn work_out_catchments(&mut self) {
        let Some(b) = self.site.catchments.as_ref() else { return };
        let mut p = json!({"coefficient": PICKS.get(b.pick).map_or("high", |(k, _)| *k)});
        let typed = b.rainfall.trim().to_string();
        if !typed.is_empty() {
            match number(&typed) {
                Some(rain) => p["rainfall"] = json!(rain),
                None => {
                    if let Some(b) = self.site.catchments.as_mut() {
                        b.error = Some(t("The rainfall is a number, in mm/h.").into());
                    }
                    return;
                }
            }
        }
        let done = self.exec("catchments", &p);
        let Some(b) = self.site.catchments.as_mut() else { return };
        match done {
            Ok(v) => {
                b.rows = v["outfalls"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|o| OutfallRow {
                        kind: o["kind"].as_str().unwrap_or_default().to_string(),
                        area: o["area_m2"].as_f64().unwrap_or(0.0),
                        c: o["c_weighted"].as_f64().unwrap_or(0.0),
                        flow: o["flow_l_min"].as_f64().unwrap_or(0.0),
                        at: point(&o["at"]),
                        id: o["id"].as_u64(),
                    })
                    .collect();
                let rain = v["rainfall"].as_f64().unwrap_or(0.0).to_string();
                b.said = match v["rainfall_from"].as_str() {
                    Some("site") => tf("Rain of {} mm/h, the project's Site and Climate.", &[&rain]),
                    Some("default") => tf("Rain of {} mm/h, the storm code's for a small area.", &[&rain]),
                    _ => tf("Rain of {} mm/h.", &[&rain]),
                };
                b.error = None;
            }
            Err(e) => {
                b.rows.clear();
                // The command's words are an agent's; a person is told what to type.
                b.error = Some(if e.contains("`rainfall`") && e.contains("is required") {
                    t("Type the rainfall, in mm/h, for the place and the return period: the storm code's own is for small areas only, and the project's Site and Climate gives none.").into()
                } else {
                    e
                });
            }
        }
    }

    /// The Drainage Check box opened and worked out.
    pub(crate) fn open_drainage_check(&mut self) {
        self.site.drainage = Some(DrainageBox::default());
        self.work_out_drainage();
    }

    fn work_out_drainage(&mut self) {
        let Some(b) = self.site.drainage.as_ref() else { return };
        let mut p = json!({});
        let typed = b.tolerance.trim().to_string();
        if !typed.is_empty() {
            match number(&typed).filter(|x| *x >= 0.0) {
                Some(area) => p["tolerance_m2"] = json!(area),
                None => {
                    if let Some(b) = self.site.drainage.as_mut() {
                        b.error = Some(t("The standing water let be is an area, in m².").into());
                    }
                    return;
                }
            }
        }
        let done = self.exec("drainage_check", &p);
        let Some(b) = self.site.drainage.as_mut() else { return };
        match done {
            Ok(v) => {
                b.warnings = v["warnings"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|w| Warning {
                        kind: w["kind"].as_str().unwrap_or_default().to_string(),
                        message: w["message"].as_str().unwrap_or_default().to_string(),
                        at: point(&w["at"]),
                        ids: w["ids"].as_array().into_iter().flatten().filter_map(Value::as_u64).collect(),
                    })
                    .collect();
                b.error = None;
            }
            Err(e) => {
                b.warnings.clear();
                b.error = Some(e);
            }
        }
    }

    /// The plan shown about `at`, 6 m across, with `ids` selected.
    pub(crate) fn show_on_ground(&mut self, at: P2, ids: Vec<Id>) {
        let level = self.plan_key().or_else(|| self.session.model.levels().first().map(|(id, _)| *id));
        if let Some(level) = level {
            if self.plan_key().is_none() {
                self.open_sheet(Sheet::Plan(level));
            }
            self.canvas.show(level, P2(at.0 - 3000.0, at.1 - 3000.0), P2(at.0 + 3000.0, at.1 + 3000.0));
        }
        if !ids.is_empty() {
            self.selection = ids;
        }
    }

    fn spacing_window(&mut self, ctx: &Context) {
        let units = self.session.model.units;
        let Some(b) = self.site.flow_spacing.as_mut() else { return };
        let (mut ok, mut close) = (false, false);
        let r = Modal::new(UiId::new("site-flow-spacing"), t("Flow Spacing")).width(360.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let l = ui.label(t("Arrows every:"));
                    ui.add_sized([120.0, 20.0], TextEdit::singleline(&mut b.text).hint_text(t("By the view's scale")))
                        .labelled_by(l.id)
                        .on_hover_text(t("Blank: 10 mm apart on the view's paper, 2 m at 1:200"));
                    ui.label(units.name());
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
        if ok {
            self.apply_flow_spacing();
        } else if close || r.should_close() {
            self.site.flow_spacing = None;
        }
    }

    /// The Flow Spacing box's spacing given to its view. A refusal stays in the box.
    pub(crate) fn apply_flow_spacing(&mut self) {
        let units = self.session.model.units;
        let Some(b) = self.site.flow_spacing.as_mut() else { return };
        let spacing = match b.text.trim() {
            "" => None,
            typed => match units.parse(typed) {
                Some(s) => Some(s),
                None => {
                    b.error = Some(t("The spacing is a length.").into());
                    return;
                }
            },
        };
        let view = b.view;
        let mut shown = bimcraft_core::graphics::graphics_of(&self.session.model, view).and_then(|g| g.flow).unwrap_or_default();
        shown.spacing = spacing;
        // A spacing alone draws nothing: with it come the arrows it spaces.
        shown.arrows = true;
        match self.exec("graphics", &json!({"view": view, "flow": shown})) {
            Ok(_) => self.site.flow_spacing = None,
            Err(e) => {
                if let Some(b) = self.site.flow_spacing.as_mut() {
                    b.error = Some(e);
                }
            }
        }
    }

    fn catchments_window(&mut self, ctx: &Context) {
        let Some(b) = self.site.catchments.as_mut() else { return };
        let (mut again, mut close) = (false, false);
        let mut show = None;
        let total: f64 = b.rows.iter().map(|r| r.area).sum();
        let r = Modal::new(UiId::new("site-catchments"), t("Catchments")).width(560.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let l = ui.label(t("Rainfall:"));
                    ui.add_sized([80.0, 20.0], TextEdit::singleline(&mut b.rainfall).hint_text(t("Automatic")))
                        .labelled_by(l.id)
                        .on_hover_text(t(
                            "mm/h, for the place and the return period. Blank: the project's Site and Climate, else the storm code's",
                        ));
                    ui.label("mm/h");
                    ui.add_space(12.0);
                    ui.label(t("Runoff coefficient:"));
                    let was = b.pick;
                    ComboBox::from_id_salt("site-catchments-pick").selected_text(t(PICKS.get(b.pick).map_or("", |(_, n)| *n))).show_ui(
                        ui,
                        |ui| {
                            for (i, (_, name)) in PICKS.iter().enumerate() {
                                ui.selectable_value(&mut b.pick, i, t(name));
                            }
                        },
                    );
                    again |= was != b.pick;
                    again |= ui.button(t("Work Out")).on_hover_text(t("Work the catchments out again")).clicked();
                });
                ui.add_space(6.0);
                if let Some(e) = &b.error {
                    ui.label(RichText::new(e).color(pal().error));
                } else {
                    ui.label(RichText::new(&b.said).color(pal().muted));
                    ui.add_space(4.0);
                    ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                        Grid::new("site-catchments-grid").num_columns(5).striped(true).spacing([16.0, 6.0]).show(ui, |ui| {
                            for head in [msg!("Drains To"), msg!("Area (m²)"), msg!("C"), msg!("Flow (L/min)"), ""] {
                                ui.label(RichText::new(t(head)).color(pal().muted));
                            }
                            ui.end_row();
                            for (i, row) in b.rows.iter().enumerate() {
                                let what = match (row.kind.as_str(), row.id) {
                                    ("drain", Some(id)) => tf("Drain {}", &[&id.to_string()]),
                                    ("sink", _) => t("Low point").to_string(),
                                    _ => t("Edge of the ground").to_string(),
                                };
                                ui.label(what);
                                ui.label(format!("{:.1}", row.area));
                                ui.label(format!("{:.2}", row.c));
                                ui.label(format!("{:.1}", row.flow));
                                if ui
                                    .small_button(t("Show"))
                                    .on_hover_text(tf("Show outfall {} in the plan", &[&(i + 1).to_string()]))
                                    .clicked()
                                {
                                    show = Some((row.at, row.id.into_iter().collect::<Vec<Id>>()));
                                }
                                ui.end_row();
                            }
                        });
                    });
                    ui.add_space(4.0);
                    ui.label(tf("{} m² of ground in all.", &[&format!("{total:.1}")]));
                }
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    close = ui.button(t("Close")).clicked();
                });
            });
        });
        if let Some((at, ids)) = show {
            self.site.catchments = None;
            self.show_on_ground(at, ids);
        } else if again {
            self.work_out_catchments();
        } else if close || r.should_close() {
            self.site.catchments = None;
        }
    }

    fn drainage_window(&mut self, ctx: &Context) {
        let Some(b) = self.site.drainage.as_mut() else { return };
        let (mut again, mut close) = (false, false);
        let mut show = None;
        let r = Modal::new(UiId::new("site-drainage-check"), t("Drainage Check")).width(600.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let l = ui.label(t("Let be standing water up to:"));
                    ui.add_sized([70.0, 20.0], TextEdit::singleline(&mut b.tolerance).hint_text("0"))
                        .labelled_by(l.id)
                        .on_hover_text(t("A low point with less water standing than this is not reported"));
                    ui.label("m²");
                    again = ui.button(t("Check Again")).clicked();
                });
                ui.add_space(6.0);
                if let Some(e) = &b.error {
                    ui.label(RichText::new(e).color(pal().error));
                } else if b.warnings.is_empty() {
                    ui.label(t("Nothing to report: no ponding, no water running at a wall, no paving too flat."));
                } else {
                    ui.label(RichText::new(tf("Warnings ({}):", &[&b.warnings.len().to_string()])).strong());
                    ScrollArea::vertical().max_height(340.0).show(ui, |ui| {
                        for (i, w) in b.warnings.iter().enumerate() {
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                if ui
                                    .small_button(t("Show"))
                                    .on_hover_text(tf("Show warning {} in the plan", &[&(i + 1).to_string()]))
                                    .clicked()
                                {
                                    show = Some((w.at, w.ids.clone()));
                                }
                                let title = match w.kind.as_str() {
                                    "ponding" => msg!("Ponding"),
                                    "toward_wall" => msg!("Water at a wall"),
                                    _ => msg!("Flat paving"),
                                };
                                ui.label(RichText::new(t(title)).strong());
                            });
                            ui.label(&w.message);
                        }
                    });
                }
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    close = ui.button(t("Close")).clicked();
                });
            });
        });
        if let Some((at, ids)) = show {
            self.site.drainage = None;
            self.show_on_ground(at, ids);
        } else if again {
            self.work_out_drainage();
        } else if close || r.should_close() {
            self.site.drainage = None;
        }
    }

    pub(crate) fn stormwater_windows(&mut self, ctx: &Context) {
        self.spacing_window(ctx);
        self.catchments_window(ctx);
        self.drainage_window(ctx);
    }
}
