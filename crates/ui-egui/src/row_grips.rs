//! What a table of rows in an order has for it, a wall's layers and a column's segments alike: a grip down each row's left edge
//! that drags it to another place, and between any two rows a place with a plus that puts a new one there.

use egui::{Color32, CursorIcon, Rect, Role, Sense, Shape, Stroke, Ui, WidgetInfo, pos2, vec2};

use crate::lang::t;
use crate::style::pal;

/// How wide a row's grip is.
pub(crate) const GRIP: f32 = 14.0;

/// A row's grip as it was drawn: where, and whether the pointer has it.
#[derive(Clone, Copy)]
pub(crate) struct Grip {
    strip: Rect,
    hot: bool,
}

/// The rows of one table as they are laid out, and the one dragged: whether it was let go.
#[derive(Default)]
pub(crate) struct Rows {
    bands: Vec<Rect>,
    dragged: Option<(usize, bool)>,
}

/// What the user did to the order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Asked {
    /// Row 0's goes before the row that is 1 now (or after the last).
    Move(usize, usize),
    /// A new one there.
    Insert(usize),
}

impl Rows {
    /// The grip of the row laid out next, `height` tall, at the left of it; `about` is its tip.
    pub(crate) fn grip(&mut self, ui: &mut Ui, height: f32, about: &str) -> Grip {
        let (handle, r) = ui.allocate_exact_size(vec2(GRIP, height), Sense::drag());
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, t("Drag to Reorder")));
        let r = r.on_hover_cursor(CursorIcon::Grab).on_hover_text(about);
        if r.dragged() || r.drag_stopped() {
            self.dragged = Some((self.bands.len(), r.drag_stopped()));
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        }
        Grip { strip: Rect::from_center_size(handle.center(), vec2(12.0, height + 2.0)), hot: r.hovered() || r.dragged() }
    }

    /// The row whose grip was asked for last takes `band` of the table.
    pub(crate) fn row(&mut self, band: Rect) {
        self.bands.push(band);
    }

    /// The places a row can go in: before each one and after the last.
    fn between(&self, i: usize) -> Option<f32> {
        match (i.checked_sub(1).and_then(|j| self.bands.get(j)), self.bands.get(i)) {
            (Some(a), Some(b)) => Some((a.bottom() + b.top()) / 2.0),
            (None, Some(b)) => Some(b.top()),
            (Some(a), None) => Some(a.bottom()),
            (None, None) => None,
        }
    }

    /// The line where the dragged row would go, or the places with their plus (`insert`, its name) across `table`; what was
    /// asked for.
    pub(crate) fn places(self, ui: &mut Ui, table: Rect, insert: &str) -> Option<Asked> {
        let line = |ui: &Ui, y: f32| {
            ui.painter().line_segment([pos2(table.left(), y), pos2(table.right(), y)], Stroke::new(2.0, pal().accent));
        };
        let mut asked = None;
        if let Some((k, dropped)) = self.dragged {
            // Dragged: the line is where it would go, and it goes there when let go.
            if let Some(at) = ui.input(|i| i.pointer.latest_pos()) {
                let to = self.bands.iter().filter(|r| r.center().y < at.y).count();
                if to != k && to != k + 1 {
                    if let Some(y) = self.between(to) {
                        line(ui, y);
                    }
                    if dropped {
                        asked = Some(Asked::Move(k, to));
                    }
                }
            }
            return asked;
        }
        for i in 0..=self.bands.len() {
            let Some(y) = self.between(i) else { continue };
            let place = Rect::from_min_max(pos2(table.left(), y - 3.0), pos2(table.right(), y + 3.0));
            // The line lights wherever the pointer is between the two, and only its plus takes the click: the boxes and
            // buttons of the rows stand closer together than a place across them could be missed.
            let plus = pos2(table.left() + 6.0, y);
            let disc = Rect::from_center_size(plus, egui::Vec2::splat(16.0));
            let r = ui.interact(disc, ui.scope_id().with(("row-insert", i)), Sense::click());
            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, insert));
            if r.hovered() || ui.rect_contains_pointer(place) {
                line(ui, y);
                ui.painter().circle_filled(plus, 6.0, pal().accent);
                let ink = Stroke::new(1.5, pal().on_context);
                ui.painter().line_segment([plus - vec2(3.0, 0.0), plus + vec2(3.0, 0.0)], ink);
                ui.painter().line_segment([plus - vec2(0.0, 3.0), plus + vec2(0.0, 3.0)], ink);
            }
            if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                asked = Some(Asked::Insert(i));
            }
        }
        asked
    }
}

impl Grip {
    /// What a row's ground is under what it draws: `fill` over `band`, and its grip with six dots, in the accent where it is
    /// one of those `marked`.
    pub(crate) fn ground(&self, band: Rect, fill: Option<Color32>, marked: bool) -> Shape {
        let mut shapes = Vec::new();
        if let Some(fill) = fill {
            shapes.push(Shape::from(egui::epaint::RectShape::filled(band, 2.0, fill)));
        }
        let (fill, dots) = match (marked, self.hot) {
            (true, _) => (pal().accent, pal().on_context),
            (false, true) => (pal().accent.gamma_multiply(0.3), pal().text),
            (false, false) => (pal().bar, pal().text),
        };
        shapes.push(Shape::from(egui::epaint::RectShape::filled(self.strip, 3.5, fill)));
        for (dx, dy) in [(-2.4, -5.0), (2.4, -5.0), (-2.4, 0.0), (2.4, 0.0), (-2.4, 5.0), (2.4, 5.0)] {
            shapes.push(Shape::circle_filled(self.strip.center() + vec2(dx, dy), 1.4, dots));
        }
        Shape::Vec(shapes)
    }
}

/// `rows` with the one at `k` put before the one that is at `to` now.
pub(crate) fn put<T>(rows: &mut Vec<T>, k: usize, to: usize) {
    if k < rows.len() {
        let row = rows.remove(k);
        rows.insert((if to > k { to - 1 } else { to }).min(rows.len()), row);
    }
}

/// A strip across a table that says which side its rows start or end at.
pub(crate) fn side(ui: &mut Ui, text: &str, colour: Color32) {
    egui::Frame::new().fill(pal().bar).corner_radius(2.0).inner_margin(egui::Margin::symmetric(6, 1)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(egui::RichText::new(text).small().strong().color(colour));
    });
}

/// The two sides' colours: a warm one and a cool one.
pub(crate) fn side_colours(ui: &Ui) -> (Color32, Color32) {
    if ui.visuals().dark_mode {
        (Color32::from_rgb(0xe0, 0xb2, 0x5a), Color32::from_rgb(0x7f, 0xb7, 0xa4))
    } else {
        (Color32::from_rgb(0x85, 0x55, 0x00), Color32::from_rgb(0x1c, 0x6a, 0x54))
    }
}
