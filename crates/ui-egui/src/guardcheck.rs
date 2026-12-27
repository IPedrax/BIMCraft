//! Check Guards: where people could fall with nothing to stop them, the stairs and ramps short of a guard or a handrail, and the
//! railings outside the building code, each a click from the place. What it finds is the core's (`guard_check`).

use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Id, Model};
use bimcraft_i18n::msg;
use egui::{Context, Pos2, RichText, ScrollArea, vec2};
use serde_json::{Value, json};
use std::sync::{Arc, Weak};

use crate::classification::category_label;
use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::style::pal;
use crate::tagcheck::finding_row;
use crate::{BimApp, Sheet};

/// A finding as the window says it, its element, and the stretch of edge it is about.
struct Finding {
    text: String,
    id: Id,
    at: Option<[P2; 2]>,
}

/// The window, open, and what it found in the model as it was then.
#[derive(Default)]
pub(crate) struct GuardCheck {
    roofs: bool,
    model: Weak<Model>,
    /// The edges, the stairs and ramps, and the railings.
    found: [Vec<Finding>; 3],
    /// The edge last gone to: a floor has several, and one is lit.
    gone: Option<[P2; 2]>,
    /// Where it stands; none until it's shown.
    at: Option<Pos2>,
}

/// What each part of the list is headed by.
const HEADS: [&str; 3] = [msg!("Edges with no guard"), msg!("Stairs and ramps"), msg!("Railings outside the building code")];

/// What the core's reply `r` says, a line each.
fn findings(m: &Model, r: &Value) -> [Vec<Finding>; 3] {
    let rows = |key: &str| r[key].as_array().into_iter().flatten();
    let long = |v: &Value| m.units.length_with_unit(v.as_f64().unwrap_or(0.0));
    let named = |id: Id| m.elements.get(id).map_or_else(|| id.to_string(), |e| format!("{} {id}", category_label(e.category())));
    let point = |v: &Value| Some(P2(v[0].as_f64()?, v[1].as_f64()?));
    let edges = rows("edges").filter_map(|e| {
        let id = e["on"].as_u64()? as Id;
        let level = e["level"].as_u64().and_then(|l| m.view_name(l as Id)).unwrap_or_default().to_string();
        let (length, drop) = (long(&e["length"]), long(&e["drop"]));
        let text = if e["parapet"].as_f64().is_some_and(|p| p > 0.0) {
            tf("{}: {} of edge over a drop of {}, the wall along it only {} high", &[&level, &length, &drop, &long(&e["parapet"])])
        } else {
            tf("{}: {} of edge over a drop of {}", &[&level, &length, &drop])
        };
        Some(Finding { text, id, at: point(&e["from"]).zip(point(&e["to"])).map(|(a, b)| [a, b]) })
    });
    let stairs = rows("stairs").filter_map(|x| {
        let id = x["id"].as_u64()? as Id;
        let left = x["side"] == "left";
        let text = match x["lacks"].as_str()? {
            "guard" if left => msg!("{}: no guard on its open left side"),
            "guard" => msg!("{}: no guard on its open right side"),
            "handrail" if left => msg!("{}: no handrail on its left side"),
            "handrail" => msg!("{}: no handrail on its right side"),
            _ => msg!("{}: too wide for two handrails, one up its middle is due"),
        };
        Some(Finding { text: tf(text, &[&named(id)]), id, at: None })
    });
    let railings = rows("railings").flat_map(|x| {
        let id = x["id"].as_u64().unwrap_or_default() as Id;
        x["findings"].as_array().cloned().unwrap_or_default().into_iter().map(move |f| (id, f))
    });
    let railings = railings.map(|(id, f)| Finding {
        text: format!("{}: {}", named(id), f["message"].as_str().unwrap_or_default().trim_start_matches("railing: ")),
        id,
        at: None,
    });
    [edges.collect(), stairs.collect(), railings.collect()]
}

impl BimApp {
    pub(crate) fn open_guard_check(&mut self) {
        self.guard_check = Some(GuardCheck::default());
    }

    pub(crate) fn guard_check_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.guard_check.take() else { return };
        // Looked over again when the project changed, and only then.
        if !Weak::ptr_eq(&d.model, &Arc::downgrade(&self.session.model)) {
            let Ok(reply) = self.exec("guard_check", &json!({"roofs": d.roofs})) else { return };
            d.model = Arc::downgrade(&self.session.model);
            d.found = findings(&self.session.model, &reply);
        }
        let (mut open, mut go) = (true, None);
        let at = d.at.unwrap_or(self.canvas.rect.min + vec2(24.0, 60.0));
        let head = Modal::new(egui::Id::unique("check-guards"), t("Check Guards")).icon(crate::icons::Icon::Railing);
        let window = egui::Window::new(t("Check Guards"))
            .title_bar(false)
            .frame(crate::popup::studio_frame(ctx))
            .current_pos(at)
            .default_width(460.0)
            .max_width(640.0);
        let shown = window.show(ctx, |ui| {
            let (close, drag) = head.title_bar(ui);
            open = !close;
            let count: usize = d.found.iter().map(Vec::len).sum();
            if count == 0 {
                ui.label(
                    RichText::new(t("Every edge over a deep drop is guarded, and the stairs, ramps and railings are inside the rules."))
                        .color(pal().muted),
                );
            }
            ScrollArea::vertical().max_height(360.0).auto_shrink([false, true]).show(ui, |ui| {
                for (head, rows) in HEADS.iter().zip(&d.found).filter(|(_, rows)| !rows.is_empty()) {
                    ui.label(RichText::new(format!("{} ({})", t(head), rows.len())).strong());
                    for row in rows {
                        if finding_row(ui, &row.text, self.selection == [row.id] && (row.at.is_none() || row.at == d.gone)).clicked() {
                            go = Some((row.id, row.at));
                        }
                    }
                }
            });
            ui.add_space(4.0);
            let tip = t("Look at the edges of roofs too: those people go on need a guard");
            if ui.checkbox(&mut d.roofs, t("Roofs too")).on_hover_text(tip).changed() {
                d.model = Weak::new();
            }
            let code = tf("Held to: {}", &[t(&self.session.model.building_code().name)]);
            ui.label(RichText::new(code).small().color(pal().muted));
            drag.drag_delta()
        });
        if let Some(r) = shown {
            d.at = Some(r.response.rect.min + r.inner.unwrap_or_default());
        }
        if let Some((id, at)) = go {
            d.gone = at;
            self.go_to_guard(id, at);
        }
        if open {
            self.guard_check = Some(d);
        }
    }

    /// Open the plan element `id` is on with it selected, zoomed to the edge `at`, or to the element.
    fn go_to_guard(&mut self, id: Id, at: Option<[P2; 2]>) {
        let m = self.session.model.clone();
        let Some(e) = m.elements.get(id) else { return };
        if let Some(level) = m.level_of(e).and_then(|g| m.elements.id(g)) {
            if self.sheet != Sheet::Plan(level) {
                self.open_sheet(Sheet::Plan(level));
            }
            let points: Vec<P2> = match (at, e) {
                (Some(edge), _) => edge.to_vec(),
                (None, Element::Railing(rl)) => bimcraft_core::stairs::railing(&m, rl).into_iter().map(|q| q.0).collect(),
                (None, _) => bimcraft_core::stairs::layout(&m, e).map_or_else(Vec::new, |l| l.walk.iter().map(|q| q.0).collect()),
            };
            if let Some(first) = points.first() {
                const ROOM: f64 = 1500.0;
                let lo = points.iter().fold(*first, |a, p| P2(a.0.min(p.0), a.1.min(p.1)));
                let hi = points.iter().fold(*first, |a, p| P2(a.0.max(p.0), a.1.max(p.1)));
                self.canvas.show(level, lo - P2(ROOM, ROOM), hi + P2(ROOM, ROOM));
            }
        }
        self.selection = vec![id];
    }
}
