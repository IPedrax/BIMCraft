//! Drafting views: a drawing of the project's own, in its own 2D coordinates, showing no model. Panned and zoomed like a
//! plan; its tools are the plan's (`canvas::BimApp::click` and `preview`), given the view as their key, so a line, a note or a
//! dimension previews under the cursor and is made as it is in a plan. Regions are sketched, tables and legends placed, and
//! Move, Copy, Rotate and a drag work as they do on a plan.

use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Id};
use bimcraft_core::render;
use bimcraft_core::table::TableKind;
use egui::{Sense, Ui};
use serde_json::json;

use crate::canvas::{self, PICK, Place, click_modifiers, color, pos};
use crate::{BimApp, Status, Tool};

/// The tools that draw in a drafting view: annotation and what edits it. The rest need a model, and say so.
fn draws_here(app: &BimApp) -> bool {
    // An annotation family's symbol or a detail item, both of which the Component tool places.
    if app.tool == Tool::Component {
        return app.placing_annotation().is_some() || app.placing_detail_item().is_some();
    }
    matches!(
        &app.tool,
        Tool::Modify
            | Tool::Move(_)
            | Tool::Copy(_)
            | Tool::Rotate { .. }
            | Tool::Mirror { .. }
            | Tool::Text
            | Tool::DetailLine(_)
            | Tool::Dimension(..)
            | Tool::Angular(_)
            | Tool::Round(..)
            | Tool::DetailGroup
            | Tool::RepeatingDetail(_)
            | Tool::Table
            | Tool::Legend
            | Tool::GraphicLegend
            | Tool::NoteBlock
            | Tool::Measure(_)
            | Tool::Split
            | Tool::Trim(_)
            | Tool::TrimTo { .. }
            | Tool::Offset
            | Tool::Linework
            | Tool::SketchLine(_)
            | Tool::SketchPick
    )
}

impl BimApp {
    /// Places the Graphic Legend of the door or window chosen in the Options Bar at `at` in drafting view `view`, then selects
    /// it and returns to Modify.
    pub(crate) fn place_graphic_legend_in_view(&mut self, view: Id, at: P2) {
        let mut params = json!({"view": view, "at": [at.0, at.1], "category": self.graphic_legend_category});
        if let Some(ty) = self.graphic_legend_type.clone() {
            params["type"] = json!(ty);
        }
        if let Some(made) = self.run("graphic_legend", params)
            && let Some(id) = made["id"].as_u64()
        {
            self.selection = vec![id];
        }
        self.set_tool(Tool::Modify);
    }

    /// Drafting view `id`, filling `ui`.
    pub(crate) fn drafting_view(&mut self, ui: &mut Ui, id: Id) {
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::CLICK | Sense::DRAG);
        let model = self.view_model();
        if !matches!(model.elements.get(id), Some(Element::DraftingView(_))) {
            self.status = Status { text: "This view isn't a drafting view.".into(), error: true, folders: Vec::new() };
            return;
        }
        let fit = |w, h| render::drafting_fit(&model, id, w, h);
        let Some((view, local)) = self.canvas.navigate(ui, &response, rect, id, fit) else { return };
        // The pointer, as the plan keeps it: the typed reading places its point from there.
        self.canvas.cursor = local.map(|q| view.mm(q));
        let drawing = render::drafting(&model, id, view);
        let lit: Vec<Id> = self.lit_selection();
        let pick = |q: (f32, f32)| drawing.pick(q, PICK);
        let hovered = local.and_then(pick);
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 0.0, color(render::PAPER));
        canvas::paint(&p, Place::at(rect.min), &drawing, &lit, hovered, self.thin, &[]);
        // A region's boundary being sketched, over the drawing, as a plan draws it.
        if let Some(sk) = self.sketch.as_mut() {
            if matches!(self.tool, Tool::Modify) {
                sk.chain_track(local.map(|q| view.mm(q)), f64::from(PICK) / view.scale);
            } else {
                sk.chain_clear();
            }
        }
        if let Some(sk) = &self.sketch {
            let over = local
                .filter(|_| matches!(self.tool, Tool::Modify | Tool::Trim(_) | Tool::TrimTo { .. }) && sk.drag.is_none())
                .and_then(|q| sk.line_at(view.mm(q), f64::from(PICK) / view.scale));
            let from: &[bimcraft_core::geom::P2] = match &self.tool {
                Tool::SketchLine(chain) if self.shape() == crate::draw::Shape::Line || chain.len() < 2 => chain,
                _ => &[],
            };
            let shift = ui.input(|i| i.modifiers.shift);
            let wanted = sk.drag.is_some() || matches!(self.tool, Tool::SketchLine(_) | Tool::SketchPick);
            let cursor = local.filter(|_| wanted).map(|q| self.snap(&model, id, &view, q, from, shift).at);
            let chain = sk.chain_members();
            sk.paint(&p, |q| pos(rect.min, view.px(q)), over, cursor, &self.sketch_lit(), &chain);
            if let (Some(q), Some(c)) = (local, cursor) {
                self.sketch_preview(&p, &view, rect.min, q, c, hovered);
            }
        }
        // What a click would make, as the plan previews it: the next segment, the note, the dimension.
        if let Some(q) = local {
            self.preview_in(&p, &model, &drawing, &view, id, id, q, hovered, ui.input(|i| i.modifiers.shift));
        }
        // A note being written, over the drawing.
        self.note_canvas(ui, &response, &p, Place::at(rect.min), &drawing);
        self.note_grip_press(ui, &response);
        self.note_grips(ui, &response, &p, Place::at(rect.min), &drawing, id);
        // A drag from an element moves the selection; from empty paper it boxes what it covers, as a plan's does.
        self.flat_drag(&p, &model, &drawing, &view, id, rect, &response, ui, local, Place::at(rect.min));
        // A click, as a plan takes it: a quick press on the move counts too, so drawing by hand never loses one.
        if let Some(at) = self.clicked_at(&response) {
            let q = (at.x - rect.min.x, at.y - rect.min.y);
            let mm = view.mm(q);
            if !draws_here(self) {
                self.status = Status {
                    text: crate::lang::t("This tool needs a plan, a section or the 3D view: open one to use it.").into(),
                    error: true,
                    folders: Vec::new(),
                };
            } else if matches!(self.tool, Tool::Table) {
                self.place_table_in_view(id, mm, TableKind::Table);
            } else if matches!(self.tool, Tool::Legend) {
                self.place_table_in_view(id, mm, TableKind::Legend);
            } else if matches!(self.tool, Tool::GraphicLegend) {
                self.place_graphic_legend_in_view(id, mm);
            } else if matches!(self.tool, Tool::NoteBlock) {
                self.place_table_in_view(id, mm, TableKind::Notes);
            } else {
                self.click(&model, (id, id), &view, q, pick(q), click_modifiers(ui));
            }
        }
        // A double click on a table opens its editor, as on a sheet.
        if response.double_clicked()
            && let Some(q) = local
            && let Some(picked) = pick(q)
            && matches!(model.elements.get(picked), Some(Element::Table(_)))
        {
            self.open_table_editor(picked);
            return;
        }
        // A double click ends a spline or a polyline at the point clicked, as Enter does.
        if response.double_clicked() && self.finishable() {
            self.finish_detail_line(id);
        }
        self.nav_bar(ui, rect, id);
    }
}
