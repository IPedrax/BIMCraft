//! Indoor Plans: what OpenStreetMap maps inside the buildings selected, by `osm_floor_plans`: their storeys, rooms, corridors, columns
//! and doors. Its own fetch, a building's ground and no more, runs on a thread as the others of the Site tab do.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize};

use egui::{Align, Button, Context, Id as UiId, Layout, RichText};
use serde_json::{Value, json};

use bimcraft_core::geo::{self, Bbox};
use bimcraft_core::model::Element;

use super::{Fetched, Job, Said, fetch_apart, query_view};
use crate::BimApp;
use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::style::pal;

/// The Indoor Plans box: what is to be made, until its fetch has come or Cancel.
pub(crate) struct PlansBox {
    /// The buildings' masses.
    masses: Vec<u64>,
    /// The box round them, which is fetched.
    bbox: Bbox,
    doors: bool,
    windows: bool,
    rooms: bool,
    /// The outer walls, floors and roof of a building that has none.
    shell: bool,
    replace: bool,
    pub(super) error: Option<String>,
}

impl BimApp {
    /// Opens the box for the buildings selected.
    pub(crate) fn open_plans(&mut self) {
        let m = &self.session.model;
        let masses: Vec<u64> = self.selection.iter().copied().filter(|id| matches!(m.elements.get(id), Some(Element::Mass(_)))).collect();
        let bbox =
            if masses.is_empty() { Err(t("Select the buildings (masses) first.").to_string()) } else { geo::floor_plans_bbox(m, &masses) };
        match bbox {
            Ok(bbox) => {
                self.site.plans =
                    Some(PlansBox { masses, bbox, doors: true, windows: true, rooms: true, shell: true, replace: false, error: None });
            }
            Err(text) => self.status = crate::Status { text, error: true, folders: Vec::new() },
        }
    }

    pub(crate) fn plans_window(&mut self, ctx: &Context) {
        // While a fetch runs, its own box is the only one: this is back, with what went wrong, if it did.
        if self.site.job.is_some() {
            return;
        }
        let offline = self.session.geo.is_none();
        let Some(b) = self.site.plans.as_mut() else { return };
        let (mut ok, mut close) = (false, false);
        let r = Modal::new(UiId::unique("site-plans"), t("Indoor Plans")).icon(crate::icons::Icon::Plan).width(480.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.add_space(6.0);
                if offline {
                    ui.label(
                        RichText::new(t(
                            "This BIMCraft has no network access (BIMCRAFT_NO_NETWORK is set, or it runs in a sandbox that has none).",
                        ))
                        .color(pal().error),
                    );
                    ui.add_space(6.0);
                }
                ui.label(tf(
                    "What OpenStreetMap maps inside the selected buildings ({}): their storeys, rooms, corridors and columns.",
                    &[&b.masses.len().to_string()],
                ));
                ui.label(
                    RichText::new(t("Few buildings are mapped inside: stations, malls, schools and museums are the likeliest."))
                        .color(pal().muted),
                );
                ui.add_space(6.0);
                ui.checkbox(&mut b.shell, t("Build the shell of a building that has none"));
                ui.checkbox(&mut b.doors, t("Doors and passages"));
                ui.checkbox(&mut b.windows, t("Windows"));
                ui.checkbox(&mut b.rooms, t("Rooms, with their names and numbers"));
                ui.checkbox(&mut b.replace, t("Make again the plans a building has already"));
                ui.add_space(6.0);
                egui::CollapsingHeader::new(t("Overpass query"))
                    .id_salt("site-plans-query")
                    .default_open(true)
                    .show(ui, |ui| query_view(ui, &geo::indoor_query(&b.bbox)));
                if let Some(e) = &b.error {
                    ui.add_space(6.0);
                    ui.label(RichText::new(e).color(pal().error));
                }
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    close = ui.button(t("Cancel")).clicked();
                    ok = ui.add_enabled(!offline, Button::new(t("Fetch"))).clicked();
                });
            });
        });
        if ok {
            self.fetch_plans(ctx);
        } else if close || r.should_close() {
            self.site.plans = None;
        }
    }

    /// Starts the box's fetch, on a thread.
    fn fetch_plans(&mut self, ctx: &Context) {
        let Some(geo) = self.session.geo.clone() else { return };
        let Some(b) = self.site.plans.as_mut() else { return };
        b.error = None;
        let bbox = b.bbox;
        let params =
            json!({"ids": b.masses, "doors": b.doors, "windows": b.windows, "rooms": b.rooms, "shell": b.shell, "replace": b.replace});
        let query = geo::indoor_query(&bbox);
        let asks = query.clone();
        match fetch_apart(ctx, move || geo.overpass(&bbox, &asks).map(|reply| Fetched::Osm { query: asks, reply })) {
            Ok(answer) => {
                self.site.job = Some(Job {
                    bbox,
                    command: "osm_floor_plans",
                    params,
                    query: Some(query),
                    progress: Arc::new((AtomicUsize::new(0), 0)),
                    stopped: Arc::new(AtomicBool::new(false)),
                    location: None,
                    answer,
                });
            }
            Err(e) => b.error = Some(e),
        }
    }

    /// The box that says what was made, over the plan of the lowest storey from the ground up.
    pub(super) fn say_plans(&mut self, v: &Value) {
        self.site.plans = None;
        let all: Vec<&Value> = v["buildings"].as_array().into_iter().flatten().collect();
        let sum = |k: &str| all.iter().filter_map(|b| b[k].as_u64()).sum::<u64>();
        let n = |k: &str| sum(k).to_string();
        let storeys: usize = all.iter().filter_map(|b| b["levels"].as_array()).map(Vec::len).sum();
        let mut lines = vec![
            tf("{} rooms on {} storeys", &[&n("rooms"), &storeys.to_string()]),
            tf("{} partitions, {} doors, {} passages and {} columns", &[&n("walls"), &n("doors"), &n("passages"), &n("columns")]),
        ];
        if sum("windows") > 0 {
            lines.push(tf("{} windows", &[&n("windows")]));
        }
        let notes = v["notes"].as_array().into_iter().flatten().filter_map(Value::as_str);
        lines.extend(notes.clone().take(8).map(str::to_string));
        let more = notes.count().saturating_sub(8);
        if more > 0 {
            lines.push(tf("… and {} more", &[&more.to_string()]));
        }
        let levels = || all.iter().filter_map(|b| b["levels"].as_array()).flatten();
        let ground = levels().find(|l| l["osm"].as_f64().is_some_and(|n| n >= 0.0)).or_else(|| levels().next());
        if let Some(name) = ground.and_then(|l| l["name"].as_str())
            && self.open_level_plan(name)
        {
            self.fit();
        }
        self.site.said = Some(Said {
            title: t("Indoor Plans").to_string(),
            lines,
            credit: v["attribution"].as_str().map(str::to_string),
            query: v["fetched"]["query"].as_str().map(str::to_string),
            masses: Vec::new(),
            plans: false,
        });
    }
}
