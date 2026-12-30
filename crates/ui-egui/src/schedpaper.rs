//! A schedule on its sheet, worked on there: the grips over its columns, which a drag makes wider or narrower, and what Properties
//! says of how it stands there. The core's `schedule` and `modify` do the work.

use std::sync::Arc;

use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Id, Model};
use bimcraft_core::render::View;
use bimcraft_core::schedule;
use bimcraft_core::sheet::placing::{self, Columns, Placing, WIDTH_MM};
use bimcraft_i18n::msg;
use eframe::egui::{self, CursorIcon, PointerButton, Pos2, Rect, Response, Shape, Stroke, Ui, vec2};
use serde_json::json;

use crate::lang::t;
use crate::style::pal;
use crate::{BimApp, Status, Tool};

/// How far over the table its grips stand, how near the pointer takes one and how far apart they are at least, screen px.
const OUT: f32 = 7.0;
const NEAR: f32 = 6.0;
const APART: f64 = 9.0;

/// The placed schedule selected on the sheet on screen, between frames: where its columns are, and the one whose edge is held.
#[derive(Default)]
pub(crate) struct Placed {
    columns: Option<(Arc<Model>, Id, Option<Columns>)>,
    held: Option<(Id, usize)>,
}

impl BimApp {
    /// The grips over the columns of the one placed schedule selected: what draws them, and whether the pointer has one.
    pub(crate) fn schedule_grips(
        &mut self,
        ui: &Ui,
        response: &Response,
        model: &Arc<Model>,
        view: &View,
        rect: Rect,
    ) -> (Vec<Shape>, bool) {
        let nothing = (Vec::new(), false);
        let [id] = *self.selection.as_slice() else {
            self.paper.table.held = None;
            return nothing;
        };
        if self.tool != Tool::Modify || !matches!(model.elements.get(id), Some(Element::Viewport(_))) {
            self.paper.table.held = None;
            return nothing;
        }
        if !matches!(&self.paper.table.columns, Some((m, of, _)) if Arc::ptr_eq(m, model) && *of == id) {
            self.paper.table.columns = Some((Arc::clone(model), id, placing::columns(model, id)));
        }
        let Some((_, _, Some(l))) = self.paper.table.columns.clone() else { return nothing };
        let Some(Element::Viewport(vp)) = model.elements.get(id) else { return nothing };
        let Some(Element::Schedule(sc)) = model.elements.get(vp.view) else { return nothing };
        // A takeoff's columns are its own.
        if sc.takeoff.is_some() {
            return nothing;
        }
        let mm = |px: f64| px / view.scale.max(f64::EPSILON);
        let screen = |p: P2| {
            let (x, y) = view.px(p);
            rect.min + vec2(x, y)
        };
        let over = -mm(f64::from(OUT));
        // None where they would stand on each other; fitted to a width, only the width itself is to be had.
        if l.edges.windows(2).any(|w| w[1] - w[0] < mm(APART)) {
            return nothing;
        }
        let last = l.edges.len().saturating_sub(2);
        let fitted = vp.table.width_mm.is_some();
        let grips: Vec<(usize, Pos2)> = (l.edges.iter().skip(1).enumerate())
            .filter(|(i, _)| !fitted || *i == last)
            .map(|(i, at)| (i, screen(l.out(*at, over))))
            .collect();
        let near = |q: Pos2| {
            let by = |g: &&(usize, Pos2)| g.1.distance(q);
            grips.iter().filter(|g| by(g) <= NEAR).min_by(|a, b| by(a).total_cmp(&by(b))).map(|(i, _)| *i)
        };
        let (pointer, pressed) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.press_origin()));
        if response.drag_started_by(PointerButton::Primary)
            && let Some(i) = pressed.and_then(near)
        {
            self.paper.table.held = Some((id, i));
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.paper.table.held = None;
        }
        let held = self.paper.table.held.filter(|(of, _)| *of == id).map(|(_, i)| i);
        let hot = held.or_else(|| pointer.filter(|q| rect.contains(*q) && response.contains_pointer()).and_then(near));
        let mut marks = Vec::new();
        for (i, q) in &grips {
            let r = if hot == Some(*i) { 4.5 } else { 3.0 };
            let pts = vec![*q + vec2(-r, 0.0), *q + vec2(0.0, -r), *q + vec2(r, 0.0), *q + vec2(0.0, r)];
            marks.push(Shape::convex_polygon(pts, pal().accent, Stroke::NONE));
        }
        let Some(i) = hot else { return (marks, false) };
        let upright = l.angle.to_radians().sin().abs() < 0.7;
        ui.ctx().set_cursor_icon(if upright { CursorIcon::ResizeHorizontal } else { CursorIcon::ResizeVertical });
        if held.is_none() {
            let said = if fitted { msg!("Drag for the width it is fitted to") } else { msg!("Drag for this column's width") };
            egui::Tooltip::always_open(ui.ctx().clone(), ui.layer_id(), response.id.with("grip tip"), egui::PopupAnchor::Pointer)
                .show(|ui| ui.label(t(said)));
            return (marks, true);
        }
        let Some(q) = pointer else { return (marks, true) };
        let across = l.within(view.mm((q.x - rect.min.x, q.y - rect.min.y))).0;
        // To half a millimetre.
        let half = |mm: f64| (mm * 2.0).round() / 2.0;
        let from = if fitted { 0.0 } else { l.edges.get(i).copied().unwrap_or(0.0) };
        let wide = if fitted { half(across.clamp(*WIDTH_MM.start(), *WIDTH_MM.end())) } else { half((across - from).clamp(1.0, 2000.0)) };
        let line = [screen(l.out(from + wide, 0.0)), screen(l.out(from + wide, l.tall))];
        marks.push(Shape::line_segment(line, Stroke::new(1.5, pal().accent)));
        if !response.drag_stopped() {
            return (marks, true);
        }
        self.paper.table.held = None;
        if fitted {
            let table = Placing { width_mm: Some(wide), ..vp.table };
            self.run("modify", json!({"id": id, "table": table}));
        } else {
            let mut fields = schedule::fields_of(sc);
            if let Some(f) = fields.iter_mut().filter(|f| !f.hidden).nth(i) {
                f.width_mm = Some(wide);
                self.run("schedule", json!({"name": sc.name, "fields": fields}));
            }
        }
        (marks, true)
    }

    /// Properties of placed schedules: their title and headings there, and the width they are fitted to.
    pub(crate) fn schedule_placing(&mut self, ui: &mut Ui, model: &Model, ids: &[Id]) {
        let of = |id: &Id| {
            let Some(Element::Viewport(v)) = model.elements.get(*id) else { return None };
            matches!(model.elements.get(v.view), Some(Element::Schedule(sc)) if !sc.is_graphic()).then_some(v.table)
        };
        let Some(all) = ids.iter().map(of).collect::<Option<Vec<Placing>>>() else { return };
        let (Some(&first), Some(&id)) = (all.first(), ids.first()) else { return };
        let mut now = first;
        for (label, value) in [(msg!("Title on This Sheet"), &mut now.title), (msg!("Headings on This Sheet"), &mut now.headings)] {
            let mut on = *value != Some(false);
            if ui.checkbox(&mut on, t(label)).changed() {
                *value = (!on).then_some(false);
            }
        }
        let units = model.units;
        ui.horizontal(|ui| {
            let mut fit = first.width_mm.is_some();
            if ui
                .checkbox(&mut fit, t(msg!("Fit to Width")))
                .on_hover_text(t(msg!("Its columns together as wide as told, texts wrapped")))
                .changed()
            {
                let wide = placing::columns(model, id).and_then(|l| l.edges.last().copied()).unwrap_or(200.0);
                now.width_mm = fit.then_some(wide.round().clamp(*WIDTH_MM.start(), *WIDTH_MM.end()));
            } else if let Some(was) = first.width_mm {
                let l = ui.label("");
                if let Some(typed) = self.field(ui, id, "placed_width", units.length(was), l.id, "") {
                    match units.parse(typed.trim()) {
                        Some(w) => now.width_mm = Some(w),
                        None => {
                            let text = crate::lang::tf("`{}` is not a length", &[typed.trim()]);
                            self.status = Status { text, error: true, folders: Vec::new() };
                        }
                    }
                }
            }
        });
        if now != first {
            // Each said, none too: what modify isn't told of stays as it was.
            let table = json!({"title": now.title, "headings": now.headings, "width_mm": now.width_mm});
            self.run("modify", json!({"ids": ids, "table": table}));
        }
    }
}
