//! What stands between the grid's rows and over its columns: the headings and totals of the groups its rows are sorted in, which
//! are no rows to pick or type in, and the headings columns share, written where they stand.

use bimcraft_core::schedule::{Alignment, groups};
use bimcraft_i18n::msg;
use egui::{Color32, Rect, Role, Sense, Stroke, TextEdit, Ui, WidgetInfo, pos2};
use serde_json::{Value, json};

use super::{Asked, HEAD, Lay, Reads, Shown, View, ink, write};
use crate::lang::t;
use crate::style::pal;

/// How far in a group's heading stands for each group round it, at zoom 1.
const STEP: f32 = 16.0;

/// Draws the groups' headings and totals in sight.
pub(super) fn draw(ui: &mut Ui, lay: &Lay, shown: &Shown, reads: &Reads, view: &View) {
    let (table, k) = (shown.table, view.zoom);
    let app = &shown.sc.appearance;
    let text = if view.dressed { Color32::BLACK } else { pal().text };
    let rule = Stroke::new(1.0, if view.dressed { Color32::from_gray(200) } else { pal().border });
    let below = lay.clip.top() + lay.head;
    let left = lay.clip.left() + lay.gutter;
    let right = (left + lay.width()).min(lay.clip.right());
    let columns = lay.shown();
    for (i, y0) in lay.bands_in_sight() {
        let Some(band) = table.bands.get(i) else { continue };
        let whole = Rect::from_min_max(pos2(left, y0), pos2(right, y0 + lay.foot));
        let sight = Rect::from_min_max(pos2(left, below), lay.clip.max);
        let area = whole.intersect(sight);
        if !area.is_positive() {
            continue;
        }
        let zone = match band {
            b if b.blank || b.within.is_some() => None,
            b if b.footer => app.total.background,
            _ => app.heading.background,
        };
        // On screen the bar's colour is the headings' alone, so groups are found by them; totals are a row in bold under a line.
        let ground = match (view.dressed, band.footer) {
            (true, _) => zone.map_or(Color32::WHITE, ink),
            (false, _) if band.footer || band.blank || band.within.is_some() => pal().surface,
            (false, _) => pal().bar,
        };
        ui.painter().rect_filled(area, 0.0, ground);
        let gutter = Rect::from_min_max(pos2(lay.clip.left(), y0), pos2(left, y0 + lay.foot)).intersect(lay.clip.with_min_y(below));
        ui.painter().rect_filled(gutter, 0.0, pal().panel);
        // A line of the schedule within it: its texts, each in the outer one's column.
        if let Some(w) = &band.within {
            let mut said = Vec::new();
            for &c in &columns {
                let (Some(column), Some(v)) = (table.columns.get(c), band.cells.get(c).and_then(Value::as_str)) else { continue };
                let (x0, x1) = lay.across(c);
                let cell = Rect::from_min_max(pos2(x0, y0), pos2(x1, y0 + lay.foot));
                write(ui, cell, lay.seen(c, true), v, 13.0 * k, text, column.alignment, w.heading);
                said.push(v);
            }
            ui.painter().hline(area.x_range(), area.bottom() - 0.5, rule);
            let about = ui.interact(area, ui.scope_id().with(("within", i)), Sense::hover());
            about.widget_info(|| WidgetInfo::labeled(Role::Label, true, said.join(" ")));
            continue;
        }
        let says = groups::said(shown.m, band);
        let inset = STEP * band.level as f32 * k;
        // It stays in sight as the columns scroll; a group's totals stand under their columns, over what they are of.
        let sums = |c: usize| band.cells.get(c).is_some_and(|v| !v.is_null());
        let from = (0..lay.columns()).find(|c| !sums(*c)).unwrap_or(lay.columns());
        let start = if from == 0 { left } else { lay.across(from).0 };
        let to = match (from..lay.columns()).find(|c| sums(*c)) {
            None => right,
            Some(c) if c < lay.frozen => lay.across(c).0,
            Some(c) => lay.across(c).0.max(lay.held()),
        };
        let mut said = says.clone();
        for &c in columns.iter().rev().filter(|_| band.footer) {
            let (Some(column), Some(v)) = (table.columns.get(c), band.cells.get(c).filter(|v| !v.is_null())) else { continue };
            let (x0, x1) = lay.across(c);
            let cell = Rect::from_min_max(pos2(x0, y0), pos2(x1, y0 + lay.foot));
            let total = reads.total_of(column, v);
            write(ui, cell, lay.seen(c, true), &total, 13.0 * k, text, column.total_alignment, true);
            said = format!("{said} {total}");
        }
        let label = Rect::from_min_max(pos2(start + inset, y0), pos2(to, y0 + lay.foot));
        if label.is_positive() {
            write(ui, label, sight, &says, 13.0 * k, text, Alignment::Left, true);
        }
        if band.footer && !view.dressed && y0 >= below {
            ui.painter().hline(area.x_range(), y0 + 0.5, Stroke::new(1.0, pal().muted));
        }
        // Inside it, or the next group's heading would cover it.
        ui.painter().hline(area.x_range(), area.bottom() - 0.5, rule);
        let about = ui.interact(area, ui.scope_id().with(("group", i)), Sense::hover());
        about.widget_info(|| WidgetInfo::labeled(Role::Label, true, &said));
    }
}

/// The columns side by side that share a heading over theirs, and it.
pub(super) fn shared(shown: &Shown) -> Vec<(usize, usize, String)> {
    let mut out: Vec<(usize, usize, String)> = Vec::new();
    for (i, over) in shown.table.columns.iter().enumerate().filter_map(|(i, c)| Some((i, c.over.as_deref()?))) {
        match out.last_mut() {
            Some((_, to, last)) if *to == i && last == over => *to = i + 1,
            _ => out.push((i, i + 1, over.to_string())),
        }
    }
    out
}

/// Which columns a heading over column `c` would stand over, and what it says now: those that share its, else those picked
/// with it, else it alone.
pub(super) fn over(shown: &Shown, view: &View, c: usize) -> (usize, usize, String) {
    if let Some(run) = shared(shown).into_iter().find(|(from, to, _)| (*from..*to).contains(&c)) {
        return run;
    }
    match view.range() {
        Some([_, (c0, c1)]) if (c0..=c1).contains(&c) => (c0, c1 + 1, String::new()),
        _ => (c, c + 1, String::new()),
    }
}

/// Draws the headings columns share, over theirs, and the one being written.
pub(super) fn headings(ui: &mut Ui, lay: &Lay, shown: &Shown, view: &mut View, asked: &mut Asked) {
    if lay.over <= 0.0 {
        return;
    }
    let k = view.zoom;
    let background = shown.sc.appearance.heading.background;
    let (fill, text) = if view.dressed { (background.map_or(Color32::WHITE, ink), Color32::BLACK) } else { (pal().bar, pal().text) };
    let mut runs = shared(shown);
    if let Some((from, to, _)) = &view.above {
        runs.retain(|(a, b, _)| b <= from || a >= to);
        runs.push((*from, *to, String::new()));
    }
    for (from, to, says) in runs {
        // Columns that stay and columns that scroll part where they do.
        let cut = lay.frozen.clamp(from, to);
        for (a, b) in [(cut, to), (from, cut)] {
            if a >= b {
                continue;
            }
            let top = lay.clip.top();
            let rect = Rect::from_min_max(pos2(lay.across(a).0, top), pos2(lay.across(b - 1).1, top + lay.over));
            let sight = lay.seen(a, false);
            let area = rect.intersect(sight);
            if !area.is_positive() {
                continue;
            }
            ui.painter().rect_filled(area, 0.0, fill);
            let id = ui.scope_id().with(("shared heading", a));
            if let Some((_, _, typed)) = view.above.as_mut().filter(|(f, _, _)| *f == from && a == from) {
                let field = ui.put(area.shrink(1.0), TextEdit::singleline(typed).id(id.with("write")));
                field.widget_info(|| WidgetInfo::text_edit(true, "", "", t(msg!("Heading Above"))));
                if field.lost_focus() {
                    let typed = typed.trim().to_string();
                    asked.change = written(shown, from, to, &typed);
                    view.above = None;
                } else if !field.has_focus() {
                    field.request_focus();
                }
                continue;
            }
            write(ui, rect, sight, t(&says), 13.0 * k, text, Alignment::Center, true);
            ui.painter().hline(area.x_range(), area.bottom(), Stroke::new(1.0, pal().border));
            ui.painter().vline(area.right(), area.y_range(), Stroke::new(1.0, pal().border));
            let r = ui.interact(area, id, Sense::click());
            r.widget_info(|| WidgetInfo::labeled(Role::ColumnHeader, true, t(&says)));
            if r.double_clicked() && shown.open {
                view.above = Some((from, to, says.clone()));
            }
            if shown.open {
                r.context_menu(|ui| {
                    if ui.button(t(msg!("Rename…"))).clicked() {
                        view.above = Some((from, to, says.clone()));
                        ui.close();
                    }
                    if ui.button(t(msg!("Remove"))).clicked() {
                        asked.change = written(shown, from, to, "");
                        ui.close();
                    }
                });
            }
        }
    }
}

/// The fields with `typed` as the heading over the columns `from` to before `to`; none, where it is empty.
pub(super) fn written(shown: &Shown, from: usize, to: usize, typed: &str) -> Option<Value> {
    let mut fields = shown.fields.to_vec();
    for c in from..to {
        let (i, _) = shown.field(c)?;
        fields.get_mut(i)?.over = (!typed.is_empty()).then(|| typed.to_string());
    }
    (fields != shown.fields).then(|| json!({"fields": fields}))
}

/// How tall the headings columns share stand, at zoom 1: nothing where none does and none is being written.
pub(super) fn tall(shown: &Shown, view: &View) -> f32 {
    if view.above.is_some() || shown.table.columns.iter().any(|c| c.over.is_some()) { HEAD - 4.0 } else { 0.0 }
}
