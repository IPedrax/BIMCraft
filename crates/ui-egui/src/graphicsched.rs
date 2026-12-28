//! Graphic Schedules: door or window types with their front elevations, listed in the Project Browser and placed on sheets as
//! schedules are. The view shows the drawing a sheet has of one, under the button that opens its editor (`table_edit.rs`).

use std::sync::Arc;

use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Id};
use bimcraft_core::render::View;
use bimcraft_core::sheet::{self, DENSITY};
use egui::{Rect, Sense, Stroke, StrokeKind, Ui, vec2};
use serde_json::json;

use crate::canvas::{Place, paint};
use crate::lang::t;
use crate::style::pal;
use crate::{BimApp, Sheet, Status, Tool};

impl BimApp {
    /// The project's Graphic Schedules: their ids and names, by name.
    pub(crate) fn graphic_schedules(&self) -> Vec<(Id, &str)> {
        let m = &self.session.model;
        let mut out: Vec<(Id, &str)> = m
            .lookup()
            .rare("schedule")
            .filter_map(|id| match m.elements.get(id) {
                Some(Element::Schedule(sc)) if sc.is_graphic() => Some((id, sc.name.as_str())),
                _ => None,
            })
            .collect();
        out.sort_by_key(|(_, name)| name.to_lowercase());
        out
    }

    /// Whether the view on screen is a Graphic Schedule.
    pub(crate) fn showing_graphic_schedule(&self) -> Option<Id> {
        match self.sheet {
            Sheet::Table(id) if self.is_graphic_schedule(id) => Some(id),
            _ => None,
        }
    }

    /// Whether `id` is a Graphic Schedule.
    pub(crate) fn is_graphic_schedule(&self, id: Id) -> bool {
        matches!(self.session.model.elements.get(id), Some(Element::Schedule(sc)) if sc.is_graphic())
    }

    /// View > Schedules > Graphic Schedule: one of the project's doors, opened; its Edit button changes what it lists.
    pub(crate) fn new_graphic_schedule(&mut self) {
        let made = self.run("graphic_schedule", json!({"category": "door"}));
        if let Some(id) = made.and_then(|r| r["id"].as_u64()) {
            self.open_sheet(Sheet::Table(id));
            self.tool = Tool::Modify;
            self.status = Status {
                text: t("Graphic Schedule created in the Project Browser: drag it onto a sheet.").into(),
                error: false,
                folders: Vec::new(),
            };
        }
    }

    /// Graphic Schedule `id` as the middle of the window shows it: its Edit button over the drawing a sheet has of it.
    pub(crate) fn graphic_schedule_view(&mut self, ui: &mut Ui, id: Id) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            if ui.button(t("Edit Graphic Schedule…")).clicked() {
                self.open_table_editor(id);
            }
        });
        ui.add_space(4.0);
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        let model = Arc::clone(&self.session.model);
        let papers = &mut self.paper;
        if !matches!(&papers.detail, Some((m, shown, _)) if Arc::ptr_eq(m, &model) && *shown == id) {
            papers.detail = sheet::draw_view(&model, id, 1.0).map(|d| (Arc::clone(&model), id, Arc::new(d)));
        }
        let Some((_, _, d)) = papers.detail.clone().filter(|(_, shown, _)| *shown == id) else { return };
        // The drawing is at paper density: its size in paper millimetres, y up.
        let size = (f64::from(d.view.width) / DENSITY, f64::from(d.view.height) / DENSITY);
        let fit = |w: u32, h: u32| {
            let room = |px: u32, mm: f64| (f64::from(px) - 48.0).max(1.0) / mm.max(1.0);
            View { angle: 0.0, scale: room(w, size.0).min(room(h, size.1)), cx: size.0 / 2.0, cy: size.1 / 2.0, width: w, height: h }
        };
        let Some((view, _)) = self.canvas.navigate(ui, &response, rect, id, fit) else { return };
        let corner = |p: P2| rect.min + vec2(view.px(p).0, view.px(p).1);
        let at = Place {
            origin: corner(P2(0.0, size.1)),
            k: (view.scale / DENSITY) as f32,
            paper: true,
            dark: crate::style::sheets_dark(),
            hide: None,
        };
        // A click on it lets the selection go, so Properties shows the schedule.
        if response.clicked() {
            self.selection.clear();
        }
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 0.0, pal().desk);
        let page = Rect::from_two_pos(at.origin, corner(P2(size.0, 0.0)));
        p.rect(page, 0.0, crate::canvas::sheet_paper(), Stroke::new(1.0, pal().border), StrokeKind::Outside);
        paint(&p, at, &d, &[], None, self.thin, &[]);
        self.nav_bar(ui, rect, id);
    }
}
