//! Typing in a schedule's cells on its sheet, gone into by a double click as a view is ([`crate::onsheet`]). What is drawn and
//! where the cells stand come from the one layout the sheet has (`sheet::split::cells`), its blocks side by side with it; what
//! is picked, typed, copied and pasted goes through the grid's own code. Its fields, sorting and filters stay in its tab.

use std::sync::Arc;

use bimcraft_core::model::Id;
use bimcraft_core::render::View as Camera;
use bimcraft_core::sheet::split;
use egui::{Painter, TextureId};

use super::*;
use crate::canvas::{Place, paint};
use crate::onsheet::Placed;

/// A placed schedule's cells on screen.
pub(super) struct Paper<'a> {
    cells: &'a split::Cells,
    /// The schedule's top left corner on screen, and points to one of its pixels.
    origin: Pos2,
    k: f32,
    columns: usize,
    clip: Rect,
}

impl Cells for Paper<'_> {
    fn rows(&self) -> usize {
        self.cells.rows().len()
    }

    fn columns(&self) -> usize {
        self.columns
    }

    fn cell(&self, r: usize, c: usize) -> Rect {
        let Some([left, top, right, bottom]) = self.cells.cell(r, c) else { return Rect::NOTHING };
        Rect::from_min_max(self.origin + vec2(left, top) * self.k, self.origin + vec2(right, bottom) * self.k)
    }

    fn sight(&self, _: usize) -> Rect {
        self.clip
    }

    fn at(&self, p: Pos2) -> Option<(usize, usize)> {
        let p = (p - self.origin) / self.k;
        self.cells.at(p.x, p.y)
    }

    fn nearest(&self, p: Pos2, was: (usize, usize)) -> (usize, usize) {
        self.at(p).unwrap_or(was)
    }

    fn numbers(&self, _: Pos2) -> bool {
        false
    }

    fn scrolls(&self, _: Pos2) -> bool {
        false
    }

    fn page(&self) -> usize {
        10
    }

    fn lettering(&self, c: usize) -> Option<f32> {
        // A text's height is less than its line's.
        Some(self.cells.lettering(c) * self.k * 1.3)
    }
}

impl BimApp {
    /// Schedule `id`, edited on its sheet: the sheet round it faded, and its cells to type in.
    pub(crate) fn schedule_on_sheet(&mut self, ui: &mut Ui, id: Id) {
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        // The canvas fits the sheet, not the schedule, where neither has been seen.
        let fit = |w: u32, h: u32| Camera { angle: 0.0, scale: 1.0, cx: 0.0, cy: 0.0, width: w, height: h };
        let Some((seen, _)) = self.canvas.navigate(ui, &response, rect, id, fit) else { return };
        let p = self.view_ground(ui, rect, true);
        let Some(viewport) = self.through.map(|t| t.viewport) else { return };
        let model = Arc::clone(&self.session.model);
        let Some(placed) = self.placed_schedule(ui, &model, viewport) else { return };
        let Some((_, sc)) = self.shown_schedule() else { return };
        let k = seen.scale as f32;
        let size = placed.cells.drawing.view;
        // The schedule's middle is the view's origin.
        let middle = rect.min + egui::Vec2::from(seen.px(bimcraft_core::geom::P2(0.0, 0.0)));
        let origin = middle - vec2(size.width as f32, size.height as f32) * k / 2.0;
        let pictures: Vec<TextureId> = placed.pictures.iter().map(egui::TextureHandle::id).collect();
        paint(
            &p,
            Place { origin, k, paper: true, dark: crate::style::sheets_dark(), hide: None },
            &placed.cells.drawing,
            &[],
            None,
            self.thin,
            &pictures,
        );

        let cells = &placed.cells;
        let table = &cells.table;
        let rows: Vec<usize> = cells.rows().collect();
        let paper = Paper { cells, origin, k, columns: table.columns.len(), clip: p.clip_rect() };
        let selected: HashSet<Id> = self.selection.iter().copied().collect();
        let marks = checks::Marks::default();
        let shown = Shown { m: &model, sc: &sc, table, fields: &[], of: &[], rows: &rows, selected: &selected, open: false, marks: &marks };
        let reads = Reads { m: &model, sc: &sc, count: table.ids.iter().map(Vec::len).sum(), show_units: self.show_units, cased: false };
        let key = self.tab_sheet();
        let mut view = self.schedule_views.remove(&key).unwrap_or_default();
        view.catch_up(&shown);
        view.keys = Some(response.id);
        let last = rows.len().saturating_sub(1);
        if view.at.is_some_and(|(r, c)| r > last || c >= paper.columns) || rows.is_empty() {
            (view.at, view.edit) = (None, None);
        }
        view.to = (view.to.0.min(last), view.to.1.min(paper.columns.saturating_sub(1)));
        if std::mem::take(&mut view.back) {
            response.request_focus();
        }
        let mut asked = Asked::default();
        mark(&p, &paper, &shown, &view);
        self.schedule_pointer(ui, &paper, &shown, &response, &mut view, &mut asked);
        let over = ui.input(|i| i.pointer.hover_pos()).filter(|_| response.hovered()).and_then(|q| paper.at(q));
        if response.double_clicked() && over.is_some() {
            edit::begin(&shown, &reads, &mut view, None, &mut asked);
        }
        if view.edit.is_none()
            && let Some((r, c)) = over
            && let Err(why) = shown.can(r, c)
        {
            response.clone().on_hover_text_at_pointer(t(why));
        }
        let (groups, lists) = (self.context_items(), self.menu_lists());
        response.context_menu(|ui| {
            if let Some(at) = view.menu_at {
                shown.photo_menu(ui, at, &mut asked);
            }
            context::menu_body(ui, &groups, &lists, &mut asked.action);
        });
        edit::field(ui, &response, &paper, &shown, &mut view, &mut asked);
        if response.has_focus() && view.edit.is_none() {
            edit::keys(ui, &shown, &reads, &mut view, &mut asked);
        }
        keys(ui, &response, &paper, &shown, &mut view, &mut asked);
        // The keys went on to a cell out of sight: the sheet comes along.
        if std::mem::take(&mut view.reveal) {
            let (cell, room) = (paper.cell(view.to.0, view.to.1), rect.shrink(24.0));
            if cell.is_finite() && !room.contains_rect(cell) {
                let to = seen.mm(((cell.center().x - rect.min.x), (cell.center().y - rect.min.y)));
                self.canvas.centre(id, to);
                ui.ctx().request_repaint();
            }
        }
        if let Some((r, c)) = asked.photos {
            self.load_photos(ui.ctx(), &shown, r, c);
        }
        self.surround.placed = Some(placed);
        self.schedule_views.insert(key, view);
        if let Some(pick) = asked.pick {
            self.pending_pick = Some(pick);
        }
        if !asked.set.is_empty() {
            self.write_cells(&asked.set);
            ui.ctx().request_repaint();
        }
        if let Some(said) = asked.said {
            self.status = crate::Status { text: said, error: false, folders: Vec::new() };
        }
        if let Some(action) = asked.action {
            self.act(action);
        }
        self.nav_bar(ui, rect, id);
    }

    /// The schedule viewport `viewport` shows, taken from what is kept of it, or laid out and drawn afresh after a change.
    fn placed_schedule(&mut self, ui: &Ui, model: &Arc<Model>, viewport: Id) -> Option<Placed> {
        let kept = self.surround.placed.take();
        if let Some(kept) = kept.filter(|p| Arc::ptr_eq(&p.of.0, model) && p.of.1 == viewport) {
            return Some(kept);
        }
        let cells = split::cells(model, viewport)?;
        // Its photos are the sheet's, sent already.
        let named = ("sheet picture", egui::TextureOptions::LINEAR);
        let pictures = crate::canvas::load_pictures(ui.ctx(), &cells.drawing, named, 1.0, &mut self.pictures);
        Some(Placed { of: (Arc::clone(model), viewport), cells, pictures })
    }
}

/// The rows picked elsewhere or here, and the cells picked, over the schedule.
fn mark(p: &Painter, paper: &Paper, shown: &Shown, view: &View) {
    let last = paper.columns.saturating_sub(1);
    let range = view.range();
    for r in 0..paper.rows() {
        let band = paper.cell(r, 0).union(paper.cell(r, last));
        if !band.intersects(p.clip_rect()) {
            continue;
        }
        if shown.ids(r).iter().any(|id| shown.selected.contains(id)) {
            p.rect_filled(band, 0.0, pal().accent.gamma_multiply(0.12));
        }
        if let Some([(r0, r1), (c0, c1)]) = range
            && (r0..=r1).contains(&r)
        {
            p.rect_filled(paper.cell(r, c0).union(paper.cell(r, c1)), 0.0, pal().accent.gamma_multiply(0.08));
        }
    }
    if view.at.is_some() {
        p.rect_stroke(paper.cell(view.to.0, view.to.1), 0.0, Stroke::new(1.5, pal().accent), egui::StrokeKind::Middle);
    }
}
