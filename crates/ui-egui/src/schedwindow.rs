//! Schedule Properties' Fields tab: the schedule's columns as one list, in their order (picked, dragged to another place,
//! taken out), and the fields there are to add, ticked in a list that is searched; the heading over a group of the dialog's rows.
//! The dialog itself, and what a change does, is `properties.rs`'s `schedule_window`.

use bimcraft_core::model::Model;
use bimcraft_core::schedule::belongs::{self, Source};
use bimcraft_core::schedule::{Field, Kind};
use bimcraft_i18n::msg;
use egui::{Align, Button, CursorIcon, Frame, Layout, Margin, RichText, Role, ScrollArea, Sense, Stroke, TextEdit, Ui, WidgetInfo, vec2};

use crate::lang::t;
use crate::schedfields;
use crate::style::pal;

/// How wide the list of columns is.
const WIDTH: f32 = 236.0;

/// What the list of columns shows beside the columns: whether the fields to add are listed in their place, what is
/// searched for among them, and the column being dragged.
#[derive(Default)]
pub(crate) struct Columns {
    adding: bool,
    search: String,
    drag: Option<usize>,
    /// The columns whose ticks were taken off since the fields to add were opened, each with where it stood: a tick
    /// put back brings its column back as it was. Forgotten at Done.
    out: Vec<(usize, Field)>,
}

impl Columns {
    /// Remember column `field`, taken out from place `at`.
    pub(crate) fn keep(&mut self, at: usize, field: Field) {
        self.out.retain(|(_, f)| f.name != field.name);
        self.out.push((at, field));
    }

    /// The column of field `name` taken out a moment ago, and where it stood.
    pub(crate) fn back(&mut self, name: &str) -> Option<(usize, Field)> {
        let i = self.out.iter().position(|(_, f)| f.name == name)?;
        Some(self.out.remove(i))
    }
}

/// What was done in the list of columns.
pub(crate) enum Did {
    /// Another column was picked.
    Picked,
    Removed(usize),
    /// A column taken from `from` to stand at `to`, counted once it is out.
    Moved {
        from: usize,
        to: usize,
    },
    /// A field ticked, to be the last column.
    Added(String),
    /// A field's tick taken off.
    TakenOut(String),
    /// A calculated value is asked for.
    Calculated,
}

/// The heading over a group of the dialog's rows: strong, with a line to the right edge.
pub(crate) fn section(ui: &mut Ui, text: &str) {
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(text).strong());
        let rest = ui.available_rect_before_wrap();
        if rest.width() > 8.0 {
            ui.painter().hline(rest.x_range(), rest.center().y, Stroke::new(1.0, pal().border));
        }
    });
    ui.add_space(2.0);
}

/// A cross to press, which takes away what it stands beside; a screen reader hears `name`.
pub(crate) fn cross(ui: &mut Ui, name: &str) -> egui::Response {
    let (cell, x) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::click());
    let x = x.on_hover_text(name);
    x.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    if x.hovered() {
        ui.painter().rect_filled(cell, 4.0, pal().bar);
    }
    let ink = Stroke::new(1.4, if x.hovered() { pal().text } else { pal().muted });
    let (c, a) = (cell.center(), 3.5);
    ui.painter().line_segment([c + vec2(-a, -a), c + vec2(a, a)], ink);
    ui.painter().line_segment([c + vec2(-a, a), c + vec2(a, -a)], ink);
    x
}

/// The symbol on a button of [`choices`]: lines of text pushed to a side, or held to the top, middle or bottom of a cell.
/// Drawn here, so no language has a letter to translate.
#[derive(Clone, Copy)]
pub(crate) enum Mark {
    Left,
    Center,
    Right,
    Top,
    Middle,
    Bottom,
}

impl Mark {
    fn paint(self, painter: &egui::Painter, cell: egui::Rect, ink: egui::Color32) {
        let c = cell.center();
        let pen = Stroke::new(1.4, ink);
        let line = |x0: f32, x1: f32, y: f32| painter.line_segment([c + vec2(x0, y), c + vec2(x1, y)], pen);
        match self {
            // Three lines of text, the middle one short, against a side or about the middle.
            Mark::Left | Mark::Center | Mark::Right => {
                let (short, long) = (4.0, 7.0);
                for (y, half) in [(-4.5, long), (0.0, short), (4.5, long - 1.5)] {
                    match self {
                        Mark::Left => line(-long, 2.0 * half - long, y),
                        Mark::Right => line(long - 2.0 * half, long, y),
                        _ => line(-half, half, y),
                    };
                }
            }
            // A cell's top and bottom edges, faint, and two lines of text at its top, its middle or its bottom.
            Mark::Top | Mark::Middle | Mark::Bottom => {
                let edge = Stroke::new(1.0, ink.gamma_multiply(0.45));
                for y in [-7.5, 7.5] {
                    painter.line_segment([c + vec2(-7.0, y), c + vec2(7.0, y)], edge);
                }
                let at = match self {
                    Mark::Top => -3.0,
                    Mark::Bottom => 3.0,
                    _ => 0.0,
                };
                line(-5.0, 5.0, at - 1.7);
                line(-5.0, 2.0, at + 1.7);
            }
        }
    }
}

/// One of a few choices as buttons in a row, each a symbol (`options`: the choice, its symbol, its word, which is its tooltip). `now` is the
/// one set here, lit; with none set, `own`, what the schedule gives, is outlined faintly. A press sets a choice, and a
/// press on the one set unsets it. `name` is what is chosen, for a screen reader: "Heading alignment: Left".
pub(crate) fn choices<T: Copy + PartialEq>(
    ui: &mut Ui,
    name: &str,
    options: &[(T, Mark, &str)],
    now: Option<T>,
    own: T,
) -> Option<Option<T>> {
    let mut chosen = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for (value, mark, word) in options {
            let set = now == Some(*value);
            let falls = now.is_none() && own == *value;
            let (cell, r) = ui.allocate_exact_size(vec2(28.0, 24.0), Sense::click());
            let said = format!("{name}: {}", t(word));
            r.widget_info(|| WidgetInfo::selected(Role::Button, true, set, said.as_str()));
            let tip = if falls { format!("{} ({})", t(word), t(msg!("the schedule's setting"))) } else { t(word).to_string() };
            let r = r.on_hover_text(tip);
            let (fill, edge, ink) = match (set, falls, r.hovered()) {
                (true, _, _) => (pal().accent, pal().accent, pal().on_context),
                (false, true, _) => (pal().control, pal().accent.gamma_multiply(0.7), pal().text),
                (false, false, true) => (pal().control, pal().border, pal().text),
                (false, false, false) => (pal().control, pal().border, pal().muted),
            };
            ui.painter().rect(cell, 4.0, fill, Stroke::new(1.0, edge), egui::StrokeKind::Inside);
            mark.paint(ui.painter(), cell, ink);
            if r.clicked() {
                chosen = Some(if set { None } else { Some(*value) });
            }
        }
    });
    chosen
}

/// Whether cells whose value is zero are left empty, ticked or not: what it becomes, when it is changed.
pub(crate) fn suppress_zero(ui: &mut Ui, now: bool) -> Option<bool> {
    let mut on = now;
    let tip = t(
        "Shows an empty cell instead of 0 when a numeric field's value is zero (e.g. a parameter with no value); the sheet, PDF, on-screen table and CSV/XLSX exports all leave those cells empty.",
    );
    ui.add_space(4.0);
    let changed = ui.checkbox(&mut on, t("Suppress zero")).on_hover_text(tip).changed();
    ui.label(RichText::new(t("Cells whose value is 0 are left empty.")).weak().small());
    changed.then_some(on)
}

/// What a field holds, as the dialog says it beside the field's name.
pub(crate) fn kind_word(kind: Kind) -> &'static str {
    match kind {
        Kind::Text => msg!("Text"),
        Kind::Number => msg!("Number"),
        Kind::Length => msg!("Length"),
        Kind::Area => msg!("Area"),
        Kind::Volume => msg!("Volume"),
        Kind::Power => msg!("Power"),
        Kind::Airflow => msg!("Airflow"),
        Kind::YesNo => msg!("Yes/No"),
        Kind::Image => msg!("Image"),
    }
}

/// Where a column dragged to height `y` would stand among rows at `rows` (each its top and bottom): before the first row
/// whose middle is below `y`, counted with the dragged one still in its place.
fn gap(rows: &[(f32, f32)], y: f32) -> usize {
    rows.iter().filter(|(top, bottom)| (top + bottom) / 2.0 < y).count()
}

/// The schedule's columns, `fields` in their order, in a frame `height` tall, with the buttons that add to them under it;
/// or, while fields are being added, the `available` ones of `source` to tick. `picked` is the column whose settings show.
#[allow(clippy::too_many_arguments)]
pub(crate) fn list(
    ui: &mut Ui,
    m: &Model,
    cat: &str,
    fields: &[Field],
    available: &[(String, Kind)],
    picked: &mut Option<usize>,
    source: &mut Option<Source>,
    st: &mut Columns,
    height: f32,
) -> Option<Did> {
    let mut did = None;
    ui.vertical(|ui| {
        ui.set_width(WIDTH);
        Frame::new().fill(pal().surface).stroke(Stroke::new(1.0, pal().border)).corner_radius(5).inner_margin(Margin::same(6)).show(
            ui,
            |ui| {
                ui.set_width(WIDTH - 14.0);
                ui.set_height(height);
                ui.horizontal(|ui| {
                    let title = if st.adding { msg!("Fields to add") } else { msg!("Scheduled fields") };
                    ui.label(RichText::new(t(title)).small().strong().color(pal().muted));
                    if !st.adding {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new(t(msg!("drag to reorder"))).small().color(pal().muted));
                        });
                    }
                });
                ui.separator();
                if st.adding {
                    if let Some(d) = to_add(ui, fields, available, source, cat, st) {
                        did = Some(d);
                    }
                } else if let Some(d) = columns(ui, m, cat, fields, picked, st) {
                    did = Some(d);
                }
            },
        );
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if st.adding {
                if ui.add(crate::popup::primary(t(msg!("Done")))).clicked() {
                    st.adding = false;
                    st.search.clear();
                    st.out.clear();
                }
            } else {
                if ui
                    .add(crate::popup::primary(t(msg!("Add Field…"))))
                    .on_hover_text(t(msg!("Tick the fields the schedule shows")))
                    .clicked()
                {
                    st.adding = true;
                }
                if ui.button(t("Calculated Value…")).clicked() {
                    did = Some(Did::Calculated);
                }
            }
        });
    });
    did
}

/// The columns, each a row: a grip to drag it by, its field (and its heading, where it has one of its own), and on the
/// picked one a cross that takes it out. A right click moves it up or down too, for who doesn't drag.
fn columns(ui: &mut Ui, m: &Model, cat: &str, fields: &[Field], picked: &mut Option<usize>, st: &mut Columns) -> Option<Did> {
    let mut did = None;
    let mut rows: Vec<(f32, f32)> = Vec::with_capacity(fields.len());
    let mut dropped = false;
    ScrollArea::vertical().id_salt("scheduled").auto_shrink([false, false]).show(ui, |ui| {
        let across = ui.max_rect().x_range();
        for (i, f) in fields.iter().enumerate() {
            let on = *picked == Some(i);
            let lit = ui.painter().add(egui::Shape::Noop);
            let row = ui.horizontal(|ui| {
                if on {
                    // The band behind the row says it is picked: its name takes no second box.
                    let look = ui.visuals_mut();
                    look.selection.bg_fill = egui::Color32::TRANSPARENT;
                    look.selection.stroke.color = pal().text;
                }
                // Its handle, a strip with six dots, as a wall type's layers have: the accent's on the picked column.
                let (grip, r) = ui.allocate_exact_size(vec2(14.0, 26.0), Sense::drag());
                r.widget_info(|| {
                    WidgetInfo::labeled(Role::Button, true, format!("{} {}", t(msg!("Drag to Reorder")), schedfields::named(&f.name)))
                });
                let r = r.on_hover_cursor(CursorIcon::Grab).on_hover_text(t(msg!("Drag to move this column")));
                let (fill, dots) = match (on, r.hovered() || st.drag == Some(i)) {
                    (true, _) => (pal().accent, pal().on_context),
                    (false, true) => (pal().accent.gamma_multiply(0.3), pal().text),
                    (false, false) => (pal().bar, pal().text),
                };
                let strip = egui::Rect::from_center_size(grip.center(), vec2(12.0, 28.0));
                ui.painter().rect_filled(strip, 3.5, fill);
                for (dx, dy) in [(-2.4, -5.0), (2.4, -5.0), (-2.4, 0.0), (2.4, 0.0), (-2.4, 5.0), (2.4, 5.0)] {
                    ui.painter().circle_filled(strip.center() + vec2(dx, dy), 1.4, dots);
                }
                if r.dragged() {
                    st.drag = Some(i);
                    ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                }
                dropped |= r.drag_stopped();
                let l = crate::properties::field_label(ui, m, cat, on, &f.name);
                if l.clicked() && !on {
                    *picked = Some(i);
                    did = Some(Did::Picked);
                }
                l.context_menu(|ui| {
                    if ui.add_enabled(i > 0, Button::new(t("Move Up"))).clicked() {
                        did = Some(Did::Moved { from: i, to: i - 1 });
                        ui.close();
                    }
                    if ui.add_enabled(i + 1 < fields.len(), Button::new(t("Move Down"))).clicked() {
                        did = Some(Did::Moved { from: i, to: i + 1 });
                        ui.close();
                    }
                    if ui.add_enabled(fields.len() > 1, Button::new(t("Remove"))).clicked() {
                        did = Some(Did::Removed(i));
                        ui.close();
                    }
                });
                if let Some(heading) = f.heading.as_deref().filter(|h| !h.is_empty()) {
                    ui.add(egui::Label::new(RichText::new(format!("· {heading}")).color(pal().muted)).truncate());
                }
                if on && fields.len() > 1 {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if cross(ui, t("Remove")).clicked() {
                            did = Some(Did::Removed(i));
                        }
                    });
                }
            });
            let rect = row.response.rect;
            if on {
                // The picked column's whole row is lit, not its name alone.
                let band = egui::Rect::from_x_y_ranges(across, rect.y_range()).expand2(vec2(0.0, 1.0));
                ui.painter().set(lit, egui::epaint::RectShape::filled(band, 4.0, pal().select_fill.gamma_multiply(0.8)));
            }
            rows.push((rect.top(), rect.bottom()));
        }
        // The column in hand: a line where it would stand, and on letting go it stands there.
        if let Some(from) = st.drag {
            let y = ui.ctx().pointer_interact_pos().map(|p| p.y);
            let at = y.map(|y| gap(&rows, y));
            if let Some(at) = at {
                let line = rows.get(at).map(|r| r.0).or_else(|| rows.last().map(|r| r.1));
                if let Some(line) = line.filter(|_| at != from && at != from + 1) {
                    ui.painter().hline(across, line - 1.0, Stroke::new(2.0, pal().accent));
                }
            }
            if dropped {
                if let Some(at) = at.filter(|at| *at != from && *at != from + 1) {
                    did = Some(Did::Moved { from, to: if at > from { at - 1 } else { at } });
                }
                st.drag = None;
            } else if !ui.input(|i| i.pointer.any_down()) {
                st.drag = None;
            }
        }
    });
    did
}

/// The fields there are, of the source picked, each with a tick when it is a column: ticked, it becomes the last
/// column; unticked, its column goes. What is typed narrows them, capitals aside.
fn to_add(
    ui: &mut Ui,
    fields: &[Field],
    available: &[(String, Kind)],
    source: &mut Option<Source>,
    cat: &str,
    st: &mut Columns,
) -> Option<Did> {
    let mut did = None;
    schedfields::from(ui, cat, source);
    let hint = t(msg!("Search fields"));
    let search = ui.add(TextEdit::singleline(&mut st.search).hint_text(hint).desired_width(f32::INFINITY));
    search.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, hint));
    let wanted = st.search.trim().to_lowercase();
    ui.add_space(2.0);
    ScrollArea::vertical().id_salt("available").auto_shrink([false, false]).show(ui, |ui| {
        let mut any = false;
        for (name, kind) in available.iter().filter(|(n, _)| belongs::split(n).map(|(s, _)| s) == *source) {
            let shown = schedfields::named(name);
            if !wanted.is_empty() && !shown.to_lowercase().contains(&wanted) {
                continue;
            }
            any = true;
            let mut on = fields.iter().any(|f| f.name == *name);
            ui.horizontal(|ui| {
                if ui.checkbox(&mut on, shown).changed() {
                    did = Some(if on { Did::Added(name.clone()) } else { Did::TakenOut(name.clone()) });
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(t(kind_word(*kind))).small().color(pal().muted));
                });
            });
        }
        if !any {
            ui.label(RichText::new(t(msg!("No field matches"))).color(pal().muted));
        }
    });
    did
}

#[cfg(test)]
mod tests {
    use super::gap;

    #[test]
    fn a_dragged_column_goes_before_the_first_row_whose_middle_is_below_the_pointer() {
        let rows = [(0.0, 20.0), (20.0, 40.0), (40.0, 60.0)];
        assert_eq!(gap(&rows, -5.0), 0);
        assert_eq!(gap(&rows, 9.0), 0);
        assert_eq!(gap(&rows, 11.0), 1);
        assert_eq!(gap(&rows, 35.0), 2);
        assert_eq!(gap(&rows, 500.0), 3);
    }
}
