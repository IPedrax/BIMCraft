//! Drafting views: a drawing of the project's own, in its own 2D coordinates, showing no model. Panned and zoomed like a
//! plan; its tools are the plan's (`canvas::BimApp::click` and `preview`), given the view as their key, so a line, a note or a
//! dimension previews under the cursor and is made as it is in a plan. Regions are sketched, tables and legends placed, and
//! Move, Copy, Rotate and a drag work as they do on a plan.

use std::sync::{Arc, Weak};

use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Id, Model};
use bimcraft_core::render::{self, Drawing, View};
use bimcraft_core::table::TableKind;
use egui::{Sense, Ui};
use serde_json::json;

use crate::canvas::{self, PICK, Shown, click_modifiers, color, pos};
use crate::pictures::Loaded;
use crate::{BimApp, Status, Tool};

/// How much of the canvas a drawing is made past each of its sides, tried in turn: less where what a drawing may hold
/// (the lines of a dense pattern) doesn't reach so far.
const PAST: [f64; 3] = [1.0, 0.25, 0.0];

/// The drafting view on screen as it was last drawn: moved with the view, and drawn again once the project has changed, the view
/// has come past what is drawn, or a zoom has ended. With it, its triangles on the card, and the textures of its pictures.
#[derive(Default)]
pub(crate) struct Drawn {
    kept: Option<(Weak<Model>, Id, Arc<Drawing>)>,
    /// The scale the view was last asked at: the same one twice, and a zoom has ended.
    scale: Option<f64>,
    /// Which of [`PAST`] the drawing took.
    past: usize,
    pub(crate) retained: crate::retained::Retained,
    textures: Loaded,
    /// How many times it was drawn.
    #[cfg(test)]
    pub(crate) times: usize,
}

/// Whether what `drawn` frames holds all `view` shows.
fn covers(drawn: &View, view: &View) -> bool {
    let ([lo, hi], [from, to]) = (drawn.shown(), view.shown());
    // A pixel of play, for the rounding between them.
    let play = 1.0 / view.scale;
    lo.0 <= from.0 + play && lo.1 <= from.1 + play && hi.0 >= to.0 - play && hi.1 >= to.1 - play
}

/// `view` with `past` of its size more on each side.
fn wider(view: View, past: f64) -> View {
    let side = |v: u32| v.saturating_add(((f64::from(v) * past).ceil() as u32).saturating_mul(2));
    View { width: side(view.width), height: side(view.height), ..view }
}

impl Drawn {
    /// What to show of drafting view `id` at `view`, which may be framed otherwise: [`Shown`] places it.
    pub(crate) fn of(&mut self, model: &Arc<Model>, id: Id, view: View) -> Arc<Drawing> {
        let weak = Arc::downgrade(model);
        let zooming = self.scale.replace(view.scale).is_some_and(|s| s != view.scale);
        let same = self.kept.as_ref().filter(|(m, of, _)| m.ptr_eq(&weak) && *of == id).map(|(.., d)| d);
        if let Some(d) = same
            && covers(&d.view, &view)
            && (d.view.scale == view.scale || zooming && (0.5..=2.0).contains(&(view.scale / d.view.scale)))
        {
            return Arc::clone(d);
        }
        if !same.is_some_and(|d| d.view.scale == view.scale) {
            self.past = 0;
        }
        let drawing = loop {
            #[cfg(test)]
            {
                self.times += 1;
            }
            let past = PAST.get(self.past).copied().unwrap_or_default();
            let d = render::drafting(model, id, wider(view, past));
            if !d.limited || past == 0.0 {
                break Arc::new(d);
            }
            self.past += 1;
        };
        self.kept = Some((weak, id, Arc::clone(&drawing)));
        drawing
    }
}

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
            | Tool::Paste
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
        // And as a picture pasted goes under it.
        self.cowork_seen.pointer = local.map(|q| (id, view.mm(q)));
        self.image_grip_drag(ui, &response, rect, &view, id, None);
        let drawing = self.drafted.of(&model, id, view);
        // A zoom shows the drawing it had, larger or smaller; the frame after it ends draws it at its own size.
        if drawing.view.scale != view.scale {
            ui.ctx().request_repaint();
        }
        let textures = self.drafted.textures.of(ui.ctx(), &drawing, &mut self.pictures);
        let drawing = Shown::new(drawing, view, rect.min);
        let place = drawing.place;
        let lit: Vec<Id> = self.lit_selection();
        let pick = |q: (f32, f32)| drawing.pick(q, PICK);
        let hovered = local.and_then(pick);
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 0.0, color(render::PAPER));
        // On the card, from triangles kept while the drawing is the same, as a plan is; else, or under a sketch, egui's shapes.
        let kept = self.sketch.is_none()
            && self.card.canvas().is_some_and(|pipeline| {
                self.drafted.retained.paint(
                    ui.ctx(),
                    &pipeline,
                    &p,
                    place,
                    rect.min,
                    drawing.drawing(),
                    &lit,
                    hovered,
                    self.thin,
                    &textures,
                )
            });
        if !kept {
            canvas::paint(&p, place, &drawing, &lit, hovered, self.thin, &textures);
        }
        self.image_frames(&p, rect, &view, id, hovered);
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
        self.note_canvas(ui, &response, &p, place, &drawing);
        self.note_grip_press(ui, &response);
        self.note_grips(ui, &response, &p, place, &drawing, id);
        // A drag from an element moves the selection; from empty paper it boxes what it covers, as a plan's does.
        self.flat_drag(&p, &model, &drawing, &view, id, rect, &response, ui, local);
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
        self.image_grip_overlay(ui, &p, rect, &view, id);
        self.nav_bar(ui, rect, id);
    }
}
