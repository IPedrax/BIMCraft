//! A toposolid type's Contour Display, Revit's: the rows that say at which heights its toposolids draw contour lines, each
//! a range with its interval, or one line, in Primary or Secondary Contours, on or off. Opened from Type Properties; OK
//! runs `type` with the rows ([the site](../../../../docs/areas/site.md#contours)).

use bimcraft_core::model::{ContourRange, ContourSub};
use egui::{Align, ComboBox, Context, Grid, Id as UiId, Layout, RichText, TextEdit};
use serde_json::json;

use crate::BimApp;
use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::style::pal;

/// A row as typed.
#[derive(Clone)]
struct Row {
    start: String,
    stop: String,
    interval: String,
    single: bool,
    sub: ContourSub,
    on: bool,
}

/// The Contour Display box: the type, and its rows as typed.
pub(crate) struct ContourDisplay {
    name: String,
    rows: Vec<Row>,
    error: Option<String>,
}

impl BimApp {
    /// Contour Display for toposolid type `name`, its rows as the type has them.
    pub(crate) fn open_contour_display(&mut self, name: &str) {
        let m = &self.session.model;
        let rows = m.types.toposolid.get(name).map(|t| t.contours.clone()).unwrap_or_default();
        let rows = rows
            .iter()
            .map(|r| Row {
                start: m.units.length(r.start),
                stop: m.units.length(r.stop),
                interval: m.units.length(r.interval),
                single: r.single,
                sub: r.sub,
                on: r.on,
            })
            .collect();
        self.site.contours = Some(ContourDisplay { name: name.to_string(), rows, error: None });
    }

    pub(crate) fn contour_display_window(&mut self, ctx: &Context) {
        let units = self.session.model.units;
        let Some(b) = self.site.contours.as_mut() else { return };
        let (mut ok, mut close, mut add) = (false, false, false);
        let mut remove = None;
        let title = tf("Contour Display: {}", &[&b.name]);
        let r = Modal::new(UiId::new("site-contour-display"), &title).width(620.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.add_space(6.0);
                ui.label(
                    RichText::new(t("Each row draws a line every interval from its start to its stop, or one at its start; the first row to draw a height wins. With none, each toposolid draws its own Contour Interval."))
                        .color(pal().muted),
                );
                ui.add_space(6.0);
                Grid::new("site-contour-rows").num_columns(7).spacing([8.0, 4.0]).show(ui, |ui| {
                    for h in ["Start", "Stop", "Increment", "Range Type", "Subcategory", "Visible", ""] {
                        ui.label(RichText::new(t(h)).strong());
                    }
                    ui.end_row();
                    for (k, row) in b.rows.iter_mut().enumerate() {
                        ui.add_sized([90.0, 20.0], TextEdit::singleline(&mut row.start).hint_text(units.name()));
                        ui.add_sized([90.0, 20.0], TextEdit::singleline(&mut row.stop).hint_text(units.name()));
                        ui.add_enabled(!row.single, TextEdit::singleline(&mut row.interval).desired_width(80.0));
                        let range = if row.single { t("Single Value") } else { t("Multiple Values") };
                        ComboBox::from_id_salt(("site-contour-range", k)).selected_text(range).show_ui(ui, |ui| {
                            ui.selectable_value(&mut row.single, false, t("Multiple Values"));
                            ui.selectable_value(&mut row.single, true, t("Single Value"));
                        });
                        let sub = match row.sub {
                            ContourSub::Primary => t("Primary Contours"),
                            ContourSub::Secondary => t("Secondary Contours"),
                        };
                        ComboBox::from_id_salt(("site-contour-sub", k)).selected_text(sub).show_ui(ui, |ui| {
                            ui.selectable_value(&mut row.sub, ContourSub::Primary, t("Primary Contours"));
                            ui.selectable_value(&mut row.sub, ContourSub::Secondary, t("Secondary Contours"));
                        });
                        ui.checkbox(&mut row.on, "");
                        if ui.small_button(t("Delete")).clicked() {
                            remove = Some(k);
                        }
                        ui.end_row();
                    }
                });
                if ui.button(t("Insert Row")).clicked() {
                    add = true;
                }
                if let Some(e) = &b.error {
                    ui.add_space(6.0);
                    ui.label(RichText::new(e).color(pal().error));
                }
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    close = ui.button(t("Cancel")).clicked();
                    ok = ui.button(t("OK")).clicked();
                });
            });
        });
        if let Some(k) = remove
            && k < b.rows.len()
        {
            b.rows.remove(k);
        }
        if add {
            // A new row as Revit's: every metre from 0 to 10 km, Primary.
            let row = Row {
                start: units.length(0.0),
                stop: units.length(10_000_000.0),
                interval: units.length(1000.0),
                single: false,
                sub: ContourSub::Primary,
                on: true,
            };
            b.rows.push(row);
        }
        if ok {
            self.apply_contour_display();
        } else if close || r.should_close() {
            self.site.contours = None;
        }
    }

    /// Runs `type` with the rows typed. A refusal stays in the box.
    fn apply_contour_display(&mut self) {
        let Some(b) = self.site.contours.as_ref() else { return };
        let units = self.session.model.units;
        let mut rows = Vec::new();
        for (k, r) in b.rows.iter().enumerate() {
            let length = |what: &str, text: &str| {
                units.parse(text).ok_or_else(|| tf("Row {}: {}: `{}` is not a length", &[&(k + 1).to_string(), t(what), text.trim()]))
            };
            let read = (|| {
                Ok::<_, String>(ContourRange {
                    start: length("Start", &r.start)?,
                    stop: length("Stop", &r.stop)?,
                    interval: if r.single { 0.0 } else { length("Increment", &r.interval)? },
                    single: r.single,
                    sub: r.sub,
                    on: r.on,
                })
            })();
            match read {
                Ok(row) => rows.push(row),
                Err(e) => {
                    if let Some(b) = self.site.contours.as_mut() {
                        b.error = Some(e);
                    }
                    return;
                }
            }
        }
        let p = json!({"category": "toposolid", "name": b.name, "contours": rows});
        match self.run("type", p) {
            Some(_) => self.site.contours = None,
            None => {
                let e = std::mem::take(&mut self.status).text;
                if let Some(b) = self.site.contours.as_mut() {
                    b.error = Some(e);
                }
            }
        }
    }
}
