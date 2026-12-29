//! View > Schedules > Graphical Column Schedule, and a graphical column schedule's own tab: its choices in a bar over the drawing, which is the core's.
//! A click on a column in it selects the columns it stands for, and what is selected is highlighted in it, as in any view.

use std::sync::Arc;

use bimcraft_core::column_schedule::{self, Kinds};
use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Id};
use bimcraft_core::render::View;
use bimcraft_core::sheet::{self, DENSITY};
use bimcraft_i18n::msg;
use egui::{ComboBox, Rect, Sense, Stroke, StrokeKind, Ui, vec2};
use serde_json::{Value, json};

use crate::canvas::{Place, paint};
use crate::lang::{t, tf};
use crate::style::pal;
use crate::{BimApp, Sheet};

/// The scales and the columns to a row the bar offers, besides those it has.
const SCALES: [f64; 9] = [20.0, 25.0, 50.0, 75.0, 100.0, 150.0, 200.0, 250.0, 500.0];
const PER_ROW: [usize; 9] = [4, 6, 8, 10, 12, 16, 20, 30, 40];

fn kinds_name(k: Kinds) -> &'static str {
    match k {
        Kinds::Structural => msg!("Structural Columns"),
        Kinds::Architectural => msg!("Architectural Columns"),
        Kinds::Both => msg!("All Columns"),
    }
}

impl BimApp {
    /// The project's graphical column schedules: their ids and names, by name.
    pub(crate) fn column_schedules(&self) -> Vec<(Id, &str)> {
        // A rare kind, kept by the lookup: the browser asks every frame.
        let m = &self.session.model;
        let mut out: Vec<(Id, &str)> = m
            .lookup()
            .rare("columnschedule")
            .filter_map(|id| match m.elements.get(id) {
                Some(Element::ColumnSchedule(cs)) => Some((id, cs.name.as_str())),
                _ => None,
            })
            .collect();
        out.sort_by_key(|(_, name)| name.to_lowercase());
        out
    }

    /// Whether the view on screen is a graphical column schedule.
    pub(crate) fn showing_column_schedule(&self) -> Option<Id> {
        match self.sheet {
            Sheet::Table(id) if matches!(self.session.model.elements.get(id), Some(Element::ColumnSchedule(_))) => Some(id),
            _ => None,
        }
    }

    /// View > Schedules > Graphical Column Schedule: a new one, opened. It lists the kinds of column the project has, so that a project with
    /// architectural columns alone doesn't open an empty view.
    pub(crate) fn make_column_schedule(&mut self) {
        let lookup = self.session.model.lookup();
        let has = |category: &str| lookup.rare(category).next().is_some();
        let kinds = if has("column") && !has("structuralcolumn") { Kinds::Architectural } else { Kinds::Structural };
        if let Some(id) = self.run("column_schedule", json!({"kinds": kinds.name()})).and_then(|r| r["id"].as_u64()) {
            self.open_sheet(Sheet::Table(id));
        }
    }

    /// Graphical column schedule `id` as the middle of the window shows it.
    pub(crate) fn column_schedule_view(&mut self, ui: &mut Ui, id: Id) {
        let model = Arc::clone(&self.session.model);
        let Some(Element::ColumnSchedule(cs)) = model.elements.get(id) else { return };
        let mut change: Option<Value> = None;
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.add_space(6.0);
            ComboBox::from_id_salt("column schedule kinds").selected_text(t(kinds_name(cs.kinds))).show_ui(ui, |ui| {
                for k in Kinds::ALL {
                    if ui.selectable_label(cs.kinds == k, t(kinds_name(k))).clicked() {
                        change = Some(json!({"kinds": k.name()}));
                    }
                }
            });
            let levels = model.levels();
            for (key, label, none, held) in
                [("from", msg!("From"), msg!("Lowest column"), cs.from), ("to", msg!("To"), msg!("Highest column"), cs.to)]
            {
                ui.label(t(label));
                let name = held.and_then(|g| model.level(g)).map_or_else(|| t(none).to_string(), |l| l.name.clone());
                ComboBox::from_id_salt(("column schedule", key)).selected_text(name).show_ui(ui, |ui| {
                    if ui.selectable_label(held.is_none(), t(none)).clicked() {
                        change = Some(json!({ key: null }));
                    }
                    for (level, l) in &levels {
                        if ui.selectable_label(held == Some(model.guid(*level)), l.name.as_str()).clicked() {
                            change = Some(json!({ key: level }));
                        }
                    }
                });
            }
            ui.label(t("Scale"));
            ComboBox::from_id_salt("column schedule scale").selected_text(model.units.scale(cs.scale)).show_ui(ui, |ui| {
                for n in SCALES {
                    if ui.selectable_label(cs.scale == n, model.units.scale(n)).clicked() {
                        change = Some(json!({"scale": n}));
                    }
                }
            });
            ui.label(t("Columns per Row"));
            ComboBox::from_id_salt("column schedule row").width(56.0).selected_text(cs.per_row.to_string()).show_ui(ui, |ui| {
                for n in PER_ROW {
                    if ui.selectable_label(cs.per_row == n, n.to_string()).clicked() {
                        change = Some(json!({"per_row": n}));
                    }
                }
            });
            let mut group = cs.group;
            if ui.checkbox(&mut group, t("Group Like Columns")).changed() {
                change = Some(json!({"group": group}));
            }
            let mut off = cs.off_grid;
            if ui.checkbox(&mut off, t("Columns off the Grids")).changed() {
                change = Some(json!({"off_grid": off}));
            }
            ui.menu_button(t("Levels"), |ui| {
                for (level, l) in &levels {
                    let guid = model.guid(*level);
                    let mut shown = !cs.hidden_levels.contains(&guid);
                    if ui.checkbox(&mut shown, l.name.as_str()).changed() {
                        let mut hidden = cs.hidden_levels.clone();
                        hidden.retain(|g| *g != guid);
                        if !shown {
                            hidden.push(guid);
                        }
                        change = Some(json!({"hidden_levels": hidden}));
                    }
                }
            });
        });
        ui.add_space(4.0);
        self.column_schedule_drawing(ui, id, cs.scale);
        if let Some(mut p) = change {
            p["id"] = json!(id);
            self.run("column_schedule", p);
        }
    }

    /// The drawing under the bar: zoomed and panned as any view, its columns picked and highlighted.
    fn column_schedule_drawing(&mut self, ui: &mut Ui, id: Id, scale: f64) {
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        let model = Arc::clone(&self.session.model);
        let Some(Element::ColumnSchedule(cs)) = model.elements.get(id) else { return };
        let papers = &mut self.paper;
        if !matches!(&papers.detail, Some((m, shown, _)) if Arc::ptr_eq(m, &model) && *shown == id) {
            papers.detail = sheet::draw_view(&model, id, scale).map(|d| (Arc::clone(&model), id, Arc::new(d)));
        }
        let Some((_, _, d)) = papers.detail.clone().filter(|(_, shown, _)| *shown == id) else {
            ui.painter_at(rect).text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                t("No columns to draw: place columns, or change what the schedule lists."),
                egui::FontId::proportional(14.0),
                pal().muted,
            );
            return;
        };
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
        // What a drawn piece stands for: every column it was drawn once for, by the one that owns it.
        let layout = column_schedule::layout(&model, cs);
        let pieces = || layout.stacks.iter().flat_map(|s| &s.pieces);
        let under = |pos: egui::Pos2| {
            let p = (pos - at.origin) / at.k.max(1e-6);
            d.pick_all_kept((p.x, p.y), 4.0 / at.k.max(1e-6)).first().copied()
        };
        let hovered = response.hover_pos().and_then(under);
        if response.clicked() {
            // As in any view: Ctrl adds, Shift takes away.
            let (add, take) = ui.input(|i| (i.modifiers.command, i.modifiers.shift));
            let hit = hovered.and_then(|h| pieces().find(|p| p.ids.first() == Some(&h))).map(|p| p.ids.clone()).unwrap_or_default();
            if take {
                self.selection.retain(|id| !hit.contains(id));
            } else {
                if !add {
                    self.selection.clear();
                }
                for one in hit {
                    if !self.selection.contains(&one) {
                        self.selection.push(one);
                    }
                }
            }
        }
        let selected: Vec<Id> =
            pieces().filter(|p| p.ids.iter().any(|i| self.selection.contains(i))).filter_map(|p| p.ids.first().copied()).collect();
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 0.0, pal().desk);
        p.rect(
            Rect::from_two_pos(at.origin, corner(P2(size.0, 0.0))),
            0.0,
            crate::canvas::sheet_paper(),
            Stroke::new(1.0, pal().border),
            StrokeKind::Outside,
        );
        paint(&p, at, &d, &selected, hovered, self.thin, &[]);
        if layout.left_out > 0 {
            let text = tf("{} places left out", &[&layout.left_out.to_string()]);
            p.text(rect.left_bottom() + vec2(10.0, -10.0), egui::Align2::LEFT_BOTTOM, text, egui::FontId::proportional(12.0), pal().muted);
        }
        self.nav_bar(ui, rect, id);
    }
}
