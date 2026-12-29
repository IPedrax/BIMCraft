//! Irrigation Check, on the Irrigation tab: a row for each zone, with what it needs of its source and how long it waters a week
//! (`irrigation_check` and `irrigation_schedule`), and what is wrong. A zone clicked, or Show beside a warning, selects what it is about and brings
//! the view to it, and Zone Schedule
//! makes the schedule of the same ([irrigation](../../../../docs/areas/irrigation.md#the-desktop)).

use bimcraft_core::model::Id;
use bimcraft_i18n::msg;
use egui::{Align, ComboBox, Context, Grid, Id as UiId, Layout, RichText, ScrollArea, Ui};
use serde_json::{Value, json};

use crate::lang::{category, t, tf};
use crate::popup::Modal;
use crate::style::pal;
use crate::{BimApp, Icon, Sheet, big_button};

/// The soils of BIMCraft's irrigation code, as the list shows them; a project's own shows its key.
const SOILS: [(&str, &str); 5] = [
    ("coarse_sandy", msg!("Coarse sand")),
    ("light_sandy", msg!("Light sand")),
    ("silt_loam", msg!("Silt loam")),
    ("clay_loam", msg!("Clay loam")),
    ("clay", msg!("Clay")),
];

fn soil_name(key: &str) -> &str {
    SOILS.iter().find(|(k, _)| *k == key).map_or(key, |(_, name)| t(name))
}

/// What is wrong, and the elements it is about.
struct Said {
    message: String,
    ids: Vec<Id>,
}

struct Row {
    zone: String,
    valve: Option<Id>,
    sprinklers: u64,
    flow: f64,
    available: Option<f64>,
    minutes: Option<f64>,
    cycles: Option<(u64, f64)>,
    why: Option<String>,
    ok: bool,
}

/// The Irrigation Check box.
pub(crate) struct CheckBox {
    soil: Option<String>,
    days: u32,
    rows: Vec<Row>,
    said: Vec<Said>,
    error: Option<String>,
}

impl BimApp {
    /// Irrigation Check: opens its box.
    pub(crate) fn irrigation_check_button(&mut self, ui: &mut Ui) {
        let tip = msg!(
            "Irrigation Check: each zone's sprinklers and flow against its source, how long it waters a week, and what is wrong with it"
        );
        if big_button(ui, Icon::Check, "Irrigation Check", self.site.irrigation_check.is_some(), tip).clicked() {
            self.site.irrigation_check = Some(CheckBox { soil: None, days: 7, rows: Vec::new(), said: Vec::new(), error: None });
            self.work_out_irrigation();
        }
    }

    fn work_out_irrigation(&mut self) {
        let Some(b) = self.site.irrigation_check.as_ref() else { return };
        let mut p = json!({"days_per_week": b.days});
        if let Some(soil) = &b.soil {
            p["soil"] = json!(soil);
        }
        let done = self.exec("irrigation_check", &json!({})).and_then(|c| Ok((c, self.exec("irrigation_schedule", &p)?)));
        let Some(b) = self.site.irrigation_check.as_mut() else { return };
        let (checked, times) = match done {
            Ok(done) => done,
            Err(e) => {
                (b.error, b.rows, b.said) = (Some(e), Vec::new(), Vec::new());
                return;
            }
        };
        let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
        let faults = |v: &Value| -> Vec<Said> {
            let said = |f: &Value| Said {
                message: f["message"].as_str().unwrap_or_default().to_string(),
                ids: list(&f["elements"]).iter().filter_map(Value::as_u64).collect(),
            };
            list(&v["faults"]).iter().map(said).collect()
        };
        let times = list(&times["zones"]);
        (b.error, b.rows, b.said) = (None, Vec::new(), faults(&checked));
        for z in list(&checked["zones"]) {
            let zone = z["zone"].as_str().unwrap_or_default().to_string();
            let time = times.iter().find(|x| x["valve"] == z["valve"]).cloned().unwrap_or_default();
            b.said.extend(faults(&z));
            b.rows.push(Row {
                zone,
                valve: z["valve"].as_u64(),
                sprinklers: z["sprinklers"].as_u64().unwrap_or(0),
                flow: z["flow_l_min"].as_f64().unwrap_or(0.0),
                available: z["available_l_min"].as_f64(),
                minutes: time["minutes_week"].as_f64(),
                cycles: time["cycles"]["a_day"].as_u64().zip(time["cycles"]["minutes_each"].as_f64()),
                why: time["why"].as_str().map(str::to_string),
                ok: z["ok"].as_bool().unwrap_or(false),
            });
        }
    }

    /// The valve, the sprinklers and the pipes of the zone of `valve`.
    fn zone_elements(&self, valve: Id) -> Vec<Id> {
        let Ok(w) = self.session.model.irrigation() else { return vec![valve] };
        let of = Some(valve);
        let heads = w.heads.iter().filter(|(_, z)| **z == of).map(|(id, _)| *id);
        std::iter::once(valve).chain(heads).chain(w.lines.iter().filter(|(_, l)| l.zone == of).map(|(id, _)| *id)).collect()
    }

    pub(crate) fn irrigation_check_window(&mut self, ctx: &Context) {
        let soils: Vec<String> =
            self.session.model.rules::<bimcraft_core::irrigation::runtime::WaterNeeds>().soils.keys().cloned().collect();
        let Some(b) = self.site.irrigation_check.as_mut() else { return };
        let (mut again, mut close, mut schedule) = (false, false, false);
        let mut show: Option<Vec<Id>> = None;
        let mut zone = None;
        let r = Modal::new(UiId::unique("site-irrigation-check"), t("Irrigation Check")).icon(Icon::Check).width(640.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let l = ui.label(t("Soil:"));
                    let now = b.soil.as_deref().map_or(t("Any"), soil_name).to_string();
                    let c = ComboBox::from_id_salt("irrigation-soil").selected_text(now).width(140.0).show_ui(ui, |ui| {
                        for soil in std::iter::once(None).chain(soils.iter().cloned().map(Some)) {
                            let name = soil.as_deref().map_or(t("Any"), soil_name).to_string();
                            again |= ui.selectable_value(&mut b.soil, soil, name).changed();
                        }
                    });
                    c.response
                        .labelled_by(l.id)
                        .on_hover_text(t("With a soil, a day's watering is broken into cycles as long as it takes the water in"));
                    ui.add_space(12.0);
                    let l = ui.label(t("Days a week:"));
                    again |= ui.add(egui::DragValue::new(&mut b.days).range(1..=7)).labelled_by(l.id).changed();
                });
                ui.add_space(8.0);
                if let Some(e) = &b.error {
                    ui.label(RichText::new(e).color(pal().error));
                } else if b.rows.is_empty() {
                    ui.label(t("No zones yet: put a zone valve in an irrigation pipe with the Irrigation Valve tool."));
                } else {
                    ScrollArea::vertical().id_salt("irrigation-zones").max_height(240.0).show(ui, |ui| {
                        Grid::new("irrigation-zones-grid").num_columns(6).striped(true).spacing([16.0, 6.0]).show(ui, |ui| {
                            for head in
                                [msg!("Zone"), msg!("Sprinklers"), msg!("Flow, L/min"), msg!("Available, L/min"), msg!("Run a week"), ""]
                            {
                                ui.label(RichText::new(if head.is_empty() { "" } else { t(head) }).strong());
                            }
                            ui.end_row();
                            for row in &b.rows {
                                if ui.link(&row.zone).on_hover_text(t("Select this zone and go to it in the view")).clicked() {
                                    zone = row.valve;
                                }
                                ui.label(row.sprinklers.to_string());
                                ui.label(format!("{:.1}", row.flow));
                                ui.label(row.available.map_or("–".into(), |x| format!("{x:.1}")));
                                let time = match (row.minutes, row.cycles) {
                                    (None, _) => "–".to_string(),
                                    (Some(m), Some((n, each))) if n > 1 => {
                                        tf("{} min, {} x {} min a day", &[&format!("{m:.0}"), &n.to_string(), &format!("{each:.0}")])
                                    }
                                    (Some(m), _) => tf("{} min", &[&format!("{m:.0}")]),
                                };
                                let time = ui.label(time);
                                if let Some(why) = &row.why {
                                    time.on_hover_text(why);
                                }
                                let (said, ink) = if row.ok { (t("OK"), pal().muted) } else { (t("Fails"), pal().error) };
                                ui.label(RichText::new(said).color(ink));
                                ui.end_row();
                            }
                        });
                    });
                }
                if !b.said.is_empty() {
                    ui.add_space(8.0);
                    ui.label(RichText::new(tf("Warnings ({}):", &[&b.said.len().to_string()])).strong());
                    ScrollArea::vertical().id_salt("irrigation-faults").max_height(180.0).show(ui, |ui| {
                        for (i, s) in b.said.iter().enumerate() {
                            ui.horizontal_wrapped(|ui| {
                                let tip = tf("Select what warning {} is about and go to it", &[&(i + 1).to_string()]);
                                if !s.ids.is_empty() && ui.small_button(t("Show")).on_hover_text(tip).clicked() {
                                    show = Some(s.ids.clone());
                                }
                                ui.label(&s.message);
                            });
                        }
                    });
                }
                ui.add_space(6.0);
                ui.label(RichText::new(t("Rain, uneven watering and the pressure valves lose are not counted.")).color(pal().muted));
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    close = ui.button(t("Close")).clicked();
                    schedule = ui
                        .button(t("Zone Schedule"))
                        .on_hover_text(t("The zones as a schedule of the project, to place on a sheet"))
                        .clicked();
                });
            });
        });
        if let Some(ids) = show.or_else(|| zone.map(|v| self.zone_elements(v))) {
            self.site.irrigation_check = None;
            self.go_to(ids);
        } else if schedule {
            self.site.irrigation_check = None;
            self.zone_schedule();
        } else if again {
            self.work_out_irrigation();
        } else if close || r.should_close() {
            self.site.irrigation_check = None;
        }
    }

    /// Opens the project's schedule of its irrigation zones, made when it has none.
    fn zone_schedule(&mut self) {
        use bimcraft_core::model::Element;
        const ZONES: &str = "irrigationzone";
        let is = |e: &Element| matches!(e, Element::Schedule(sc) if sc.of == ZONES);
        let there = self.session.model.elements.iter().find(|(_, e)| is(e)).map(|(id, _)| *id);
        let id = there.or_else(|| {
            let name = tf("{} Schedule", &[&category(ZONES, false)]);
            self.run("schedule", json!({"category": ZONES, "name": name}))?["id"].as_u64()
        });
        if let Some(id) = id {
            self.open_sheet(Sheet::Table(id));
        }
    }
}
