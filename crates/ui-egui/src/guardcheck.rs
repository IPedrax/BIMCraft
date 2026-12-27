//! Check Guards: where people could fall with nothing to stop them, the stairs and ramps short of a guard or a handrail, and the
//! railings outside the building code, each a click from the place. What it finds is the core's (`guard_check`).

use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Id, Model};
use bimcraft_core::units::Units;
use bimcraft_i18n::msg;
use egui::{Context, Painter, Pos2, Rect, RichText, ScrollArea, Shape, Stroke, vec2};
use serde_json::{Value, json};
use std::sync::{Arc, Weak};

use crate::classification::category_label;
use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::properties::group_header;
use crate::style::{canvas_pal, pal};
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
    /// The parts folded away.
    folded: [bool; 3],
    /// Where it stands; none until it's shown.
    at: Option<Rect>,
}

/// What each part of the list is headed by.
const HEADS: [&str; 3] = [msg!("Edges with no guard"), msg!("Stairs and ramps"), msg!("Railings outside the building code")];

/// How wide the window opens.
const WIDTH: f32 = 400.0;

/// A stair, a ramp or a railing as a person tells it: by its mark, else by its type and its level.
pub(crate) fn named(m: &Model, id: Id) -> String {
    let Some(e) = m.elements.get(id) else { return id.to_string() };
    let kind = category_label(e.category());
    let mark = e.params().and_then(|p| p.get("Mark")).and_then(Value::as_str).unwrap_or_default().trim();
    if !mark.is_empty() {
        return format!("{kind} {mark}");
    }
    let of = match e {
        Element::Stair(s) => s.type_name.as_str(),
        Element::Railing(r) => r.type_name.as_str(),
        _ => "",
    };
    let level = m.level_of(e).and_then(|g| m.elements.id(g)).and_then(|l| m.view_name(l)).unwrap_or_default();
    let name = if of.is_empty() { kind.to_string() } else { of.to_string() };
    if level.is_empty() { name } else { format!("{name}, {level}") }
}

/// What the core's reply `r` says, a line each.
fn findings(m: &Model, r: &Value) -> [Vec<Finding>; 3] {
    let rows = |key: &str| r[key].as_array().into_iter().flatten();
    // An edge is told by eye from its size: whole inches are enough.
    let about = |mm: f64| {
        if matches!(m.units, Units::Inches | Units::FeetInches) { m.units.length_to(mm, Some(0)) } else { m.units.length_with_unit(mm) }
    };
    let point = |v: &Value| Some(P2(v[0].as_f64()?, v[1].as_f64()?));
    // A wall short by a hair is not rounded up to the height it falls short of.
    let inch = Units::Inches.counted().0;
    let low = |mm: f64| about(if m.units.imperial() { (mm / inch).floor() * inch } else { mm });
    let size = |v: &Value| v.as_f64().unwrap_or(0.0);
    let edges = rows("edges").filter_map(|e| {
        let id = e["on"].as_u64()? as Id;
        let level = e["level"].as_u64().and_then(|l| m.view_name(l as Id)).unwrap_or_default().to_string();
        let (length, drop) = (about(size(&e["length"])), about(size(&e["drop"])));
        let text = if e["parapet"].as_f64().is_some_and(|p| p > 0.0) {
            tf("{} · {} edge · {} drop · wall only {} high", &[&level, &length, &drop, &low(size(&e["parapet"]))])
        } else {
            tf("{} · {} edge · {} drop", &[&level, &length, &drop])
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
        Some(Finding { text: tf(text, &[&named(m, id)]), id, at: None })
    });
    let railings = rows("railings").flat_map(|x| {
        let id = x["id"].as_u64().unwrap_or_default() as Id;
        x["findings"].as_array().cloned().unwrap_or_default().into_iter().map(move |f| (id, f))
    });
    let railings =
        railings.map(|(id, f)| Finding { text: format!("{}: {}", named(m, id), crate::codes::railing_said(m.units, &f)), id, at: None });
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
        // By the view's right edge at first, clear of the middle, where the plan is.
        let at = d.at.map_or(
            self.canvas.rect.right_top()
                + vec2(-WIDTH - 40.0, 48.0).max(vec2(-WIDTH - 40.0, self.options_rect.bottom() - self.canvas.rect.top() + 8.0)),
            |r| r.min,
        );
        let head = Modal::new(egui::Id::unique("check-guards"), t("Check Guards")).icon(crate::icons::Icon::Railing);
        let window = egui::Window::new(t("Check Guards"))
            .title_bar(false)
            .frame(crate::popup::studio_frame(ctx))
            .current_pos(at)
            .default_width(WIDTH)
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
                let parts = HEADS.iter().zip(&d.found).zip(&mut d.folded).filter(|((_, rows), _)| !rows.is_empty());
                for ((head, rows), folded) in parts {
                    if group_header(ui, &format!("{} ({})", t(head), rows.len()), !*folded) {
                        *folded = !*folded;
                    }
                    if *folded {
                        continue;
                    }
                    for row in rows {
                        if finding_row(ui, &row.text, self.selection == [row.id] && (row.at.is_none() || row.at == d.gone)).clicked() {
                            go = Some((row.id, row.at));
                        }
                    }
                }
            });
            ui.add_space(4.0);
            let tip = t("Look at the edges of roofs too: those people go on need a guard");
            if ui.checkbox(&mut d.roofs, t("Include Roof Edges")).on_hover_text(tip).changed() {
                d.model = Weak::new();
            }
            let code = tf("Checked against: {}", &[t(&self.session.model.building_code().name)]);
            ui.label(RichText::new(code).small().color(pal().muted));
            ui.add_space(6.0);
            drag.drag_delta()
        });
        if let Some(r) = shown {
            d.at = Some(r.response.rect.translate(r.inner.unwrap_or_default()));
        }
        if let Some((id, at)) = go {
            d.gone = at;
            self.go_to_guard(id, at, d.at);
        }
        if open {
            self.guard_check = Some(d);
        }
    }

    /// Open the plan element `id` is on with it selected, zoomed to the edge `at`, or to the element, clear of the `window`.
    fn go_to_guard(&mut self, id: Id, at: Option<[P2; 2]>, window: Option<Rect>) {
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
                self.canvas.show_in(level, lo - P2(ROOM, ROOM), hi + P2(ROOM, ROOM), beside(self.canvas.rect, window));
            }
        }
        self.selection = vec![id];
    }

    /// The edge last gone to, lit on the plan it is on while its floor stays selected.
    pub(crate) fn guard_edge(&self) -> Option<[P2; 2]> {
        let d = self.guard_check.as_ref()?;
        let edge = d.gone?;
        let row = d.found[0].iter().find(|row| row.at == Some(edge) && self.selection == [row.id])?;
        let m = &self.session.model;
        let level = m.elements.get(row.id).and_then(|e| m.level_of(e)).and_then(|g| m.elements.id(g))?;
        (self.sheet == Sheet::Plan(level)).then_some(edge)
    }

    /// Draw the edge last gone to: a strip along it, as the edge a click would take is lit.
    pub(crate) fn paint_guard_edge(&self, p: &Painter, screen: impl Fn(P2) -> Pos2) {
        let Some(edge) = self.guard_edge() else { return };
        let ends = edge.map(screen);
        p.add(Shape::line_segment(ends, Stroke::new(12.0, canvas_pal().hover.gamma_multiply(0.25))));
        p.add(Shape::line_segment(ends, Stroke::new(5.0, canvas_pal().hover)));
    }
}

/// The wider side of the canvas `whole` that `window` leaves free; all of it with no window on it, or where neither side is of use.
fn beside(whole: Rect, window: Option<Rect>) -> Rect {
    let Some(w) = window.filter(|w| w.intersects(whole)) else { return whole };
    let left = Rect::from_min_max(whole.min, egui::pos2(w.left(), whole.bottom()));
    let right = Rect::from_min_max(egui::pos2(w.right(), whole.top()), whole.max);
    let free = if left.width() >= right.width() { left } else { right };
    if free.width() >= 200.0 { free } else { whole }
}
