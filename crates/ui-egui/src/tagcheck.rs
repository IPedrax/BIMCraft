//! Check Tags: what to look at in the plans' tags before they go out, each finding a click from the place. What it finds is the
//! core's ([`bimcraft_core::tag_spots::check`]).

use bimcraft_core::model::{Element, Id, Model};
use bimcraft_i18n::msg;
use egui::{Context, RichText, ScrollArea};
use serde_json::{Value, json};
use std::sync::{Arc, Weak};

use crate::classification::category_label;
use crate::lang::{t, tf};
use crate::style::pal;
use crate::{BimApp, Sheet};

/// A finding, as the window says it, and the elements to go to.
type Finding = (String, Vec<Id>);

/// The window, open: what it looks over, and what it found in the model as it was then.
pub(crate) struct TagCheck {
    /// The plan it was opened on and whether its ceiling plan; none, the plans on sheets.
    view: Option<(Id, bool)>,
    model: Weak<Model>,
    /// The name of each plan, and what it found there.
    found: Vec<(Id, String, Vec<Finding>)>,
}

/// Element `id` as a finding names it: a tag by what it says and names, a door by its mark.
fn named(m: &Model, id: Id) -> String {
    match m.elements.get(id) {
        Some(Element::Tag(tag)) => {
            let host = m.elements.get(tag.host).map_or_else(String::new, |e| category_label(e.category()));
            let says = m.tag_text(tag).replace('\n', " ");
            tf("tag “{}” ({})", &[&says, &host])
        }
        Some(e) => format!("{} {id}", category_label(e.category())),
        None => id.to_string(),
    }
}

/// What the core's reply `v` for one plan says, a line each.
fn findings(m: &Model, v: &Value) -> Vec<Finding> {
    let id = |v: &Value| v.as_u64().map(|id| id as Id);
    let list = |key: &str| v[key].as_array().into_iter().flatten();
    let mut rows = Vec::new();
    for pair in list("overlapping") {
        if let (Some(a), Some(b)) = (id(&pair[0]), id(&pair[1])) {
            rows.push((tf("Overlapping: {} and {}", &[&named(m, a), &named(m, b)]), vec![a, b]));
        }
    }
    let kinds = [
        ("empty", msg!("Says nothing: {}")),
        ("cut", msg!("Cut by the crop: {}")),
        ("leader_off", msg!("Leader ends off what it names: {}")),
        ("maybe_missing", msg!("No tag, others here have one: {}")),
    ];
    for (key, text) in kinds {
        rows.extend(list(key).filter_map(id).map(|a| (tf(text, &[&named(m, a)]), vec![a])));
    }
    rows
}

impl BimApp {
    /// Look over the tags of the plan on screen; from any other view, those of the plans on sheets.
    pub(crate) fn open_tag_check(&mut self) {
        let view = match self.sheet {
            Sheet::Plan(id) => Some((id, false)),
            Sheet::Ceiling(id) => Some((id, true)),
            _ => None,
        };
        self.tag_check = Some(TagCheck { view, model: Weak::new(), found: Vec::new() });
    }

    pub(crate) fn tag_check_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.tag_check.take() else { return };
        // Looked over again when the project changed, and only then.
        if !Weak::ptr_eq(&d.model, &Arc::downgrade(&self.session.model)) {
            let ask = d.view.map_or_else(|| json!({}), |(view, ceiling)| json!({"view": view, "ceiling": ceiling}));
            let Ok(reply) = self.exec("tag_check", &ask) else { return };
            let m = &self.session.model;
            d.model = Arc::downgrade(m);
            d.found = (reply["views"].as_array().into_iter().flatten())
                .filter_map(|v| {
                    let name = v["name"].as_str().unwrap_or_default().to_string();
                    Some((v["view"].as_u64()? as Id, name, findings(m, v)))
                })
                .collect();
        }
        let (mut open, mut go) = (true, None);
        // Over the plan to start with, clear of the ribbon and the views' tabs.
        let at = self.canvas.rect.min + egui::vec2(24.0, 60.0);
        egui::Window::new(t("Check Tags")).open(&mut open).default_pos(at).default_width(420.0).collapsible(false).show(ctx, |ui| {
            let count: usize = d.found.iter().map(|(_, _, rows)| rows.len()).sum();
            if d.found.is_empty() {
                ui.label(RichText::new(t("No plan is on a sheet. Open a plan to check its tags.")).color(pal().muted));
            } else if count == 0 {
                ui.label(RichText::new(t("Every tag here can be read.")).color(pal().muted));
            }
            ScrollArea::vertical().max_height(320.0).auto_shrink([false, true]).show(ui, |ui| {
                for (plan, name, rows) in d.found.iter().filter(|(_, _, rows)| !rows.is_empty()) {
                    ui.label(RichText::new(name).strong());
                    for (text, ids) in rows {
                        if ui.selectable_label(self.selection == *ids, text).clicked() {
                            go = Some((*plan, ids.clone()));
                        }
                    }
                }
            });
        });
        if let Some((plan, ids)) = go {
            self.go_to_tags(plan, d.view.is_some_and(|(_, ceiling)| ceiling), ids);
        }
        if open {
            self.tag_check = Some(d);
        }
    }

    /// Open plan `plan` with `ids` selected, zoomed to them.
    fn go_to_tags(&mut self, plan: Id, ceiling: bool, ids: Vec<Id>) {
        let m = &self.session.model;
        let points: Vec<_> = (ids.iter())
            .flat_map(|id| match m.elements.get(*id) {
                Some(Element::Tag(tag)) => m.tag_head(tag).map_or_else(Vec::new, |(a, b)| vec![a, b]),
                _ => m.anchor(*id).into_iter().collect(),
            })
            .collect();
        let sheet = if ceiling { Sheet::Ceiling(plan) } else { Sheet::Plan(plan) };
        if self.sheet != sheet {
            self.open_sheet(sheet);
        }
        self.selection = ids;
        if let Some(first) = points.first() {
            const ROOM: f64 = 1500.0;
            let lo = points.iter().fold(*first, |a, p| bimcraft_core::geom::P2(a.0.min(p.0), a.1.min(p.1)));
            let hi = points.iter().fold(*first, |a, p| bimcraft_core::geom::P2(a.0.max(p.0), a.1.max(p.1)));
            let room = bimcraft_core::geom::P2(ROOM, ROOM);
            self.canvas.show(plan, lo - room, hi + room);
        }
    }
}
