//! Schedules to a spreadsheet and back, from the grid's bar: which file, how a text file is written, and what a file brought
//! back changes, shown to be ticked before any of it is written. All of it is `schedule_export` and `schedule_import`.

use std::collections::BTreeSet;
use std::path::Path;

use bimcraft_core::model::Element;
use bimcraft_core::schedule::{self, Kind};
use bimcraft_i18n::msg;
use egui::{Align, Checkbox, ComboBox, Context, Id as UiId, Label, Layout, RichText, ScrollArea, Ui, vec2};
use serde_json::{Value, json};

use crate::lang::{t, tf};
use crate::popup::{self, Modal};
use crate::style::pal;
use crate::{BimApp, Status};

/// The height of a line of the review, and the widths of its columns: the tick, the cell, the row, the field, three values.
const LINE: f32 = 22.0;
const WIDTHS: [f32; 7] = [24.0, 130.0, 120.0, 130.0, 126.0, 128.0, 128.0];

/// A file read and not yet applied: what it changes, and which of it is ticked.
pub(crate) struct Review {
    path: String,
    schedule: String,
    pub(crate) report: Value,
    /// The cells of the file to write, by their places there.
    pub(crate) ticked: BTreeSet<String>,
    error: String,
}

/// How a schedule goes to a text file.
pub(crate) struct TextFile {
    schedule: String,
    separator: usize,
    quotes: usize,
    title: bool,
    headings: bool,
    totals: bool,
    guids: bool,
    shown: bool,
    decimal_comma: bool,
}

const SEPARATORS: [(&str, &str); 5] = [
    ("comma", msg!("Comma")),
    ("semicolon", msg!("Semicolon")),
    ("tab", msg!("Tab")),
    ("space", msg!("Space")),
    ("bar", msg!("Vertical bar")),
];
const QUOTES: [(&str, &str); 3] = [("needed", msg!("Where needed")), ("all", msg!("Every cell")), ("none", msg!("None"))];

impl TextFile {
    fn new(schedule: String) -> TextFile {
        let (title, headings, totals, guids) = (false, true, true, true);
        TextFile { schedule, separator: 0, quotes: 0, title, headings, totals, guids, shown: false, decimal_comma: false }
    }

    fn params(&self) -> Value {
        let named = |all: &[(&str, &str)], i: usize| all.get(i).map(|x| x.0).unwrap_or_default().to_string();
        json!({"schedules": self.schedule, "separator": named(&SEPARATORS, self.separator), "quotes": named(&QUOTES, self.quotes),
               "title": self.title, "headings": self.headings, "totals": self.totals, "guids": self.guids,
               "values": if self.shown { "shown" } else { "exact" }, "decimal_comma": self.decimal_comma})
    }
}

fn list<'a>(report: &'a Value, key: &str) -> &'a [Value] {
    report[key].as_array().map_or(&[], Vec::as_slice)
}

/// `name` as a file may be called.
fn file_name(name: &str, extension: &str) -> String {
    let kept: String = name.chars().map(|c| if "<>:\"/\\|?*".contains(c) || c.is_control() { '-' } else { c }).collect();
    format!("{}.{extension}", kept.trim())
}

/// One line of the review.
enum Line<'a> {
    Title(String),
    /// A change, or a conflict.
    Cell(&'a Value),
    Refused(&'a Value),
    Note(String),
}

fn lines(report: &Value) -> Vec<Line<'_>> {
    let mut out = Vec::new();
    let titled = |out: &mut Vec<Line>, title: &str, n: usize| {
        if n > 0 {
            out.push(Line::Title(tf(title, &[&n.to_string()])));
        }
    };
    let (changed, conflicts, refused) = (list(report, "changed"), list(report, "conflicts"), list(report, "refused"));
    titled(&mut out, msg!("Changed in the file: {}"), changed.len());
    out.extend(changed.iter().map(Line::Cell));
    titled(&mut out, msg!("Changed in the file and in the project: {}. Tick the ones to take from the file."), conflicts.len());
    out.extend(conflicts.iter().map(Line::Cell));
    titled(&mut out, msg!("Can't be changed: {}"), refused.len());
    out.extend(refused.iter().map(Line::Refused));
    let row = |v: &Value| format!("{}  {}", v["at"].as_str().unwrap_or_default(), v["row"].as_str().unwrap_or_default());
    let (gone, new, left) = (list(report, "gone"), list(report, "new_rows"), list(report, "left_out"));
    titled(&mut out, msg!("Rows whose elements are no longer in the project: {}"), gone.len());
    out.extend(gone.iter().map(|v| Line::Note(row(v))));
    titled(&mut out, msg!("Rows added in the file, which make no elements: {}"), new.len());
    out.extend(new.iter().map(|v| Line::Note(row(v))));
    titled(&mut out, msg!("Passed over: {}"), left.len());
    out.extend(left.iter().map(|v| Line::Note(v.as_str().unwrap_or_default().to_string())));
    if let Some(n) = report["absent_rows"].as_u64().filter(|n| *n > 0) {
        out.push(Line::Title(tf("Rows taken out of the file: {}. Their elements stay.", &[&n.to_string()])));
    }
    out
}

impl BimApp {
    /// The bar's Spreadsheet menu.
    pub(super) fn spreadsheet_menu(&mut self, ui: &mut Ui, name: &str) {
        ui.menu_button(t(msg!("Spreadsheet")), |ui| {
            let ctx = ui.ctx().clone();
            let excel = || rfd::AsyncFileDialog::new().add_filter(t("Excel workbook"), &["xlsx"]);
            if ui.button(t(msg!("Export to Excel…"))).on_hover_text(t(msg!("A workbook to type in and import again"))).clicked() {
                ui.close();
                let schedule = json!(name);
                let dialog = excel().set_file_name(file_name(name, "xlsx"));
                self.ask_file(&ctx, dialog, true, move |app, path| app.export_schedules(&path, json!({"schedules": schedule})));
            }
            if ui.button(t(msg!("Export All Schedules to Excel…"))).on_hover_text(t(msg!("One workbook, a sheet for each"))).clicked() {
                ui.close();
                let of = |(id, e): (&u64, &Element)| matches!(e, Element::Schedule(_)).then_some(*id);
                let mut all: Vec<Value> = self.session.model.elements.iter().filter_map(of).map(|id| json!(id)).collect();
                if all.is_empty() {
                    all.push(json!(name));
                }
                let dialog = excel().set_file_name(file_name(t(msg!("Schedules")), "xlsx"));
                self.ask_file(&ctx, dialog, true, move |app, path| app.export_schedules(&path, json!({"schedules": all})));
            }
            if ui.button(t(msg!("Export as Text…"))).on_hover_text(t(msg!("CSV or TXT, with a separator of your choice"))).clicked() {
                ui.close();
                self.schedule_text = Some(TextFile::new(name.to_string()));
            }
            ui.separator();
            let tip = msg!("Bring back what was typed in an exported file; you see every change before it is made");
            if ui.button(t(msg!("Import…"))).on_hover_text(t(tip)).clicked() {
                ui.close();
                let dialog = rfd::AsyncFileDialog::new().add_filter(t("Spreadsheets"), &["xlsx", "csv", "txt"]);
                let name = name.to_string();
                self.ask_file(&ctx, dialog, false, move |app, path| app.review_schedules(&path, &name));
            }
        });
    }

    /// Writes schedules to the file at `path`, as `p` says.
    pub(crate) fn export_schedules(&mut self, path: &Path, mut p: Value) {
        p["path"] = json!(path.to_string_lossy());
        if self.run("schedule_export", p).is_some() {
            self.status = Status { text: tf("Written to {}", &[&path.display().to_string()]), error: false, folders: Vec::new() };
        }
    }

    /// Reads the file at `path` and shows what it changes; a text file is of schedule `name`.
    pub(crate) fn review_schedules(&mut self, path: &Path, name: &str) {
        let path = path.to_string_lossy().into_owned();
        let Some(report) = self.run("schedule_import", json!({"path": path, "schedule": name, "dry_run": true})) else { return };
        let ticked = list(&report, "changed").iter().filter_map(|x| x["at"].as_str().map(String::from)).collect();
        self.schedule_review = Some(Review { path, schedule: name.to_string(), report, ticked, error: String::new() });
    }

    /// The windows of the bar's Spreadsheet menu.
    pub(crate) fn schedule_exchange_windows(&mut self, ctx: &Context) {
        self.schedule_text_window(ctx);
        self.schedule_review_window(ctx);
    }

    fn schedule_text_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.schedule_text.take() else { return };
        let (mut export, mut close) = (false, false);
        let r = Modal::new(UiId::unique("schedule-text"), t("Export as Text")).icon(crate::icons::Icon::Schedule).width(420.0).show(
            ctx,
            |ui| {
                popup::body(ui, |ui| {
                    let pick = |ui: &mut Ui, label: &str, all: &[(&str, &str)], at: &mut usize| {
                        ui.horizontal(|ui| {
                            let l = ui.label(tf("{}:", &[t(label)]));
                            let said = all.get(*at).map_or("", |x| t(x.1));
                            let c = ComboBox::from_id_salt(label).selected_text(said).width(160.0).show_ui(ui, |ui| {
                                for (i, (_, word)) in all.iter().enumerate() {
                                    ui.selectable_value(at, i, t(word));
                                }
                            });
                            c.response.labelled_by(l.id);
                        });
                    };
                    pick(ui, msg!("Separator"), &SEPARATORS, &mut d.separator);
                    pick(ui, msg!("Quotes"), &QUOTES, &mut d.quotes);
                    ui.add_space(4.0);
                    ui.checkbox(&mut d.title, t(msg!("The schedule's title")));
                    ui.checkbox(&mut d.headings, t(msg!("Column headings")));
                    ui.checkbox(&mut d.totals, t(msg!("Totals")));
                    ui.checkbox(&mut d.shown, t(msg!("Values as the schedule shows them")));
                    ui.checkbox(&mut d.decimal_comma, t(msg!("A comma before the decimals")));
                    ui.checkbox(&mut d.guids, t(msg!("A column of GUIDs, so the file can be imported again")));
                });
                popup::footer(ui, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        close = ui.button(t("Cancel")).clicked();
                        export = ui.add(crate::popup::primary(t("Export…"))).clicked();
                    });
                });
            },
        );
        if export {
            let (p, txt) = (d.params(), d.separator > 1);
            let csv = || rfd::AsyncFileDialog::new().add_filter("CSV", &["csv"]);
            let text = |dialog: rfd::AsyncFileDialog| dialog.add_filter(t("Text"), &["txt"]);
            // The usual ending for the separator is offered first.
            let dialog = if txt { text(rfd::AsyncFileDialog::new()).add_filter("CSV", &["csv"]) } else { text(csv()) };
            let dialog = dialog.set_file_name(file_name(&d.schedule, if txt { "txt" } else { "csv" }));
            self.ask_file(ctx, dialog, true, move |app, path| app.export_schedules(&path, p));
        } else if !close && !r.should_close() {
            self.schedule_text = Some(d);
        }
    }

    fn schedule_review_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.schedule_review.take() else { return };
        let (mut apply, mut close) = (false, false);
        let Review { path, schedule, report, ticked, error } = &mut d;
        let lines = lines(report);
        let every: Vec<&str> = list(report, "changed").iter().chain(list(report, "conflicts")).filter_map(|x| x["at"].as_str()).collect();
        let r = Modal::new(UiId::unique("schedule-review"), t("Import Schedules"))
            .icon(crate::icons::Icon::Schedule)
            .width(800.0)
            .min_height(420.0)
            .show(ctx, |ui| {
                popup::body(ui, |ui| {
                    ui.add(Label::new(RichText::new(path.as_str()).color(pal().muted)).truncate());
                    ui.add_space(4.0);
                    if every.is_empty() {
                        ui.label(t("The file says nothing that the project doesn't."));
                    } else {
                        ui.horizontal(|ui| {
                            if ui.button(t("Tick All")).clicked() {
                                ticked.extend(every.iter().map(|at| (*at).to_string()));
                            }
                            if ui.button(t("Tick None")).clicked() {
                                ticked.clear();
                            }
                        });
                        let words = [
                            "",
                            msg!("Cell"),
                            msg!("Row"),
                            msg!("Field"),
                            msg!("When exported"),
                            msg!("In the project"),
                            msg!("In the file"),
                        ];
                        row(ui, |ui, i| {
                            cell(ui, i, RichText::new(words.get(i).map_or("", |w| t(w))).strong());
                        });
                    }
                    ui.separator();
                    let height = (popup::body_room(ui) - 170.0).clamp(LINE * 4.0, 420.0);
                    ScrollArea::vertical().id_salt("schedule-review").max_height(height).auto_shrink([false, true]).show_rows(
                        ui,
                        LINE,
                        lines.len(),
                        |ui, range| {
                            for line in lines.get(range).into_iter().flatten() {
                                self.review_line(ui, line, ticked);
                            }
                        },
                    );
                    if !error.is_empty() {
                        ui.add_space(6.0);
                        ui.label(RichText::new(error.as_str()).color(pal().error));
                    }
                });
                popup::footer(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(tf("Cells to write: {}", &[&ticked.len().to_string()]));
                        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                            close = ui.button(t("Cancel")).clicked();
                            apply = ui.add_enabled(!ticked.is_empty(), crate::popup::primary(t("Import"))).clicked();
                        });
                    });
                });
            });
        if apply {
            let of = |key: &str, ticked_ones: bool| -> Vec<&str> {
                list(report, key).iter().filter_map(|x| x["at"].as_str()).filter(|at| ticked.contains(*at) == ticked_ones).collect()
            };
            let p = json!({"path": path, "schedule": schedule, "take": of("conflicts", true), "leave": of("changed", false)});
            match self.exec("schedule_import", &p) {
                Ok(done) => {
                    let (n, left) = (list(&done, "changed").len().to_string(), list(&done, "refused").len());
                    let mut said = vec![tf("Cells changed from the file: {}.", &[&n])];
                    if left > 0 {
                        said.push(tf("Cells left as they were: {}.", &[&left.to_string()]));
                    }
                    self.status = Status { text: said.join("\n"), error: false, folders: Vec::new() };
                    return;
                }
                Err(e) => *error = e,
            }
        }
        if !close && !r.should_close() {
            self.schedule_review = Some(d);
        }
    }

    fn review_line(&self, ui: &mut Ui, line: &Line, ticked: &mut BTreeSet<String>) {
        let word = |v: &Value, key: &str| v[key].as_str().unwrap_or_default().to_string();
        match line {
            Line::Title(text) => {
                ui.allocate_ui_with_layout(vec2(ui.available_width(), LINE), Layout::left_to_right(Align::Center), |ui| {
                    ui.add(Label::new(RichText::new(text).strong()).truncate());
                });
            }
            Line::Note(text) => {
                ui.allocate_ui_with_layout(vec2(ui.available_width(), LINE), Layout::left_to_right(Align::Center), |ui| {
                    ui.add_space(WIDTHS[0]);
                    ui.add(Label::new(text).truncate());
                });
            }
            Line::Refused(v) => {
                ui.allocate_ui_with_layout(vec2(ui.available_width(), LINE), Layout::left_to_right(Align::Center), |ui| {
                    ui.add_space(WIDTHS[0]);
                    let what = format!("{}  {}  {}: ", word(v, "at"), word(v, "row"), word(v, "field"));
                    ui.label(what);
                    ui.add(Label::new(RichText::new(t(&word(v, "reason"))).color(pal().muted)).truncate());
                });
            }
            Line::Cell(v) => {
                let at = word(v, "at");
                let mut on = ticked.contains(&at);
                row(ui, |ui, i| match i {
                    0 => {
                        let name = tf("Take {}", &[&at]);
                        let r = ui.add(Checkbox::without_text(&mut on));
                        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, &name));
                    }
                    1 => cell(ui, i, RichText::new(&at)),
                    2 => cell(ui, i, RichText::new(word(v, "row"))),
                    3 => cell(ui, i, RichText::new(word(v, "field"))),
                    4 => cell(ui, i, RichText::new(self.review_value(v, "was")).color(pal().muted)),
                    5 => cell(ui, i, RichText::new(self.review_value(v, "now"))),
                    _ => cell(ui, i, RichText::new(self.review_value(v, "file")).strong()),
                });
                if on {
                    ticked.insert(at);
                } else {
                    ticked.remove(&at);
                }
            }
        }
    }

    /// A value of a change as the project's schedules show one, with its unit.
    pub(super) fn review_value(&self, change: &Value, key: &str) -> String {
        let m = &self.session.model;
        let kind: Kind = serde_json::from_value(change["kind"].clone()).unwrap_or(Kind::Text);
        let show = schedule::Show {
            units: m.units,
            display: &m.display,
            decimals: m.decimals,
            show_units: true,
            signs: m.signs.clone(),
            rounding: m.rounding,
        };
        let text = schedule::shown_formatted(show, kind, None, &change[key]);
        if change[key].is_boolean() { t(&text).to_string() } else { text }
    }
}

/// A line of the review's table: each cell in its column's width.
fn row(ui: &mut Ui, mut add: impl FnMut(&mut Ui, usize)) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for (i, w) in WIDTHS.iter().enumerate() {
            ui.allocate_ui_with_layout(vec2(*w, LINE), Layout::left_to_right(Align::Center), |ui| {
                ui.set_min_width(*w);
                add(ui, i);
            });
        }
    });
}

fn cell(ui: &mut Ui, column: usize, text: RichText) {
    let width = WIDTHS.get(column).copied().unwrap_or(80.0) - 6.0;
    ui.scope(|ui| {
        ui.set_max_width(width);
        ui.add(Label::new(text).truncate());
    });
}
