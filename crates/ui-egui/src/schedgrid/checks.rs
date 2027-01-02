//! A schedule's checks and what changed since a snapshot, in the grid: the cells marked, the bar's Check and Compare menus and
//! their windows. All of it is `schedule_check`, `schedule_snapshot` and `schedule_compare`; what fails and what changed the core
//! says ([`check::problems`], [`snapshot::since`]).

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use bimcraft_core::model::{Id, Model, Schedule};
use bimcraft_core::schedule::check::{self, Check, Problem, Rule};
use bimcraft_core::schedule::snapshot::{self, Comparison, Stand};
use bimcraft_core::schedule::{self, Column, Kind, Table, cells};
use bimcraft_i18n::msg;
use egui::{Align, Color32, ComboBox, Context, Id as UiId, Label, Layout, Modifiers, RichText, ScrollArea, TextEdit, Ui, WidgetInfo, vec2};
use serde_json::{Value, json};

use super::{Asked, Reads, Shown, View};
use crate::lang::{t, tf};
use crate::popup::{self, Modal};
use crate::style::pal;
use crate::{BimApp, Status};

/// The cells of one table that fail a check, and those that changed since the snapshot it is compared with.
#[derive(Default)]
pub(crate) struct Marks {
    table: Option<Arc<Table>>,
    pub(crate) problems: Vec<Problem>,
    /// The first problem of each cell, and of each row whose field is not shown.
    at: HashMap<(usize, Option<usize>), usize>,
    pub(crate) since: Option<Comparison>,
}

/// Why a cell or a row is marked.
pub(super) enum Mark<'a> {
    Fails(&'a Problem),
    /// It said this.
    Was(&'a Value),
    New,
}

impl Marks {
    /// Those of `table`, kept in `view` until there is another.
    pub(super) fn of(m: &Model, id: Option<Id>, sc: &Schedule, table: Option<&Arc<Table>>, view: &mut View) -> Arc<Marks> {
        if let Some(kept) = &view.marks
            && let (Some(a), Some(b)) = (&kept.table, table)
            && Arc::ptr_eq(a, b)
        {
            return Arc::clone(kept);
        }
        let problems = table.and_then(|x| check::problems(m, id, sc, x).ok()).unwrap_or_default();
        let mut at = HashMap::new();
        for (i, p) in problems.iter().enumerate() {
            at.entry((p.row, p.column)).or_insert(i);
        }
        let since = table.and_then(|x| snapshot::since(m, id, sc, x));
        let made = Arc::new(Marks { table: table.cloned(), problems, at, since });
        view.marks = Some(Arc::clone(&made));
        made
    }

    fn problem(&self, row: usize, column: Option<usize>) -> Option<Mark<'_>> {
        self.at.get(&(row, column)).and_then(|i| self.problems.get(*i)).map(Mark::Fails)
    }

    /// The mark of the cell at `row` of the table and `column`.
    pub(super) fn cell(&self, row: usize, column: usize) -> Option<Mark<'_>> {
        self.problem(row, Some(column)).or_else(|| match self.since.as_ref()?.rows.get(row)? {
            Stand::Changed(cells) => cells.iter().find(|(i, _)| *i == column).map(|(_, was)| Mark::Was(was)),
            Stand::Same | Stand::Added => None,
        })
    }

    /// The mark of `row` itself: it is new, or what fails is a field no column shows.
    pub(super) fn row(&self, row: usize) -> Option<Mark<'_>> {
        let new = || matches!(self.since.as_ref()?.rows.get(row)?, Stand::Added).then_some(Mark::New);
        self.problem(row, None).or_else(new)
    }
}

impl Mark<'_> {
    pub(super) fn fails(&self) -> bool {
        matches!(self, Mark::Fails(_))
    }

    /// Laid over the cell, whatever it is filled with.
    pub(super) fn tint(&self) -> Color32 {
        match self {
            Mark::Fails(_) => pal().error.gamma_multiply(0.2),
            Mark::Was(_) => Color32::from_rgb(255, 184, 28).gamma_multiply(0.3),
            Mark::New => Color32::from_rgb(64, 176, 80).gamma_multiply(0.35),
        }
    }

    pub(super) fn said(&self, sc: &Schedule) -> String {
        match self {
            Mark::Fails(p) => sc.checks.get(p.check).map(|c| format!("{}: {}", t(&c.field), why(c))).unwrap_or_default(),
            Mark::Was(_) => String::new(),
            Mark::New => t(msg!("New since the snapshot")).to_string(),
        }
    }

    pub(super) fn tip(&self, shown: &Shown, reads: &Reads, column: &Column) -> String {
        match self {
            Mark::Fails(p) => shown.sc.checks.get(p.check).map(why).unwrap_or_default(),
            Mark::Was(v) => {
                let was = reads.cell(column, v);
                if was.is_empty() { t(msg!("It was empty")).to_string() } else { tf(msg!("It was: {}"), &[&was]) }
            }
            Mark::New => self.said(shown.sc),
        }
    }
}

/// What is said of a cell that fails `c`: its own message, or its rule's.
fn why(c: &Check) -> String {
    if let Some(text) = c.message.as_ref().filter(|x| !x.trim().is_empty()) {
        return text.clone();
    }
    let said = match c.rule {
        Rule::Required => msg!("It has no value"),
        Rule::Unique => msg!("Another has the same value"),
        Rule::Range => msg!("It is outside the range allowed"),
        Rule::OneOf => msg!("It is not one of the values allowed"),
        Rule::Formula => msg!("The check's formula does not hold"),
    };
    t(said).to_string()
}

fn rule_name(rule: Rule) -> &'static str {
    match rule {
        Rule::Required => msg!("Has a value"),
        Rule::Unique => msg!("Is unique"),
        Rule::Range => msg!("Is in a range"),
        Rule::OneOf => msg!("Is one of"),
        Rule::Formula => msg!("Formula holds"),
    }
}

/// The windows of the Check and Compare menus.
#[derive(Default)]
pub(crate) struct Dialogs {
    checks: Option<Checks>,
    keep: Option<Keep>,
    pub(crate) changes: Option<Changes>,
    /// The tab's Column Width, and the elements Delete Rows asks about.
    pub(super) width: Option<super::ribbon::Width>,
    pub(super) deleting: Option<Vec<Id>>,
}

impl Dialogs {
    pub(crate) fn open(&self) -> bool {
        self.checks.is_some() || self.keep.is_some() || self.changes.is_some() || self.width.is_some() || self.deleting.is_some()
    }
}

/// The checks being written.
struct Checks {
    schedule: Value,
    lines: Vec<Written>,
    /// The fields that may be checked, the schedule's own first, and what each holds.
    fields: Vec<(String, Kind)>,
    on_sheet: bool,
    error: String,
}

/// One check as it is typed.
struct Written {
    check: Check,
    /// The range's ends, and the values or the formula.
    min: String,
    max: String,
    text: String,
}

/// A snapshot being taken, or renamed.
struct Keep {
    schedule: Value,
    name: String,
    note: String,
    /// All of the project's schedules, not the one on screen alone.
    all: bool,
    rename: Option<String>,
    error: String,
}

/// What changed in a schedule, listed.
pub(crate) struct Changes {
    pub(crate) report: Value,
}

/// A number of a check (mm, m² or m³) in the project's units, as [`cells::typed`] reads it back. A length is rounded as drawings
/// round one, so what was not typed over keeps the number it had ([`Written::read`]).
fn typed_as(m: &Model, kind: Kind, x: f64) -> String {
    let short = |x: f64| ((x * 1e6).round() / 1e6).to_string();
    match kind {
        Kind::Length => m.units.length(x),
        Kind::Area => short(m.display.area(m.units, x * 1e6).0),
        Kind::Volume => short(m.display.volume(m.units, x * 1e9).0),
        Kind::Power => short(m.units.power(x).0),
        Kind::Airflow => short(m.units.airflow(x).0),
        _ => x.to_string(),
    }
}

impl Written {
    fn of(m: &Model, check: Check, kind: Kind) -> Written {
        let end = |x: Option<f64>| x.map(|x| typed_as(m, kind, x)).unwrap_or_default();
        let value = |v: &Value| v.as_f64().map_or_else(|| v.as_str().map_or_else(|| v.to_string(), String::from), |x| typed_as(m, kind, x));
        let text = match &check.formula {
            Some(formula) => formula.clone(),
            None => check.values.iter().map(value).collect::<Vec<_>>().join("; "),
        };
        Written { min: end(check.min), max: end(check.max), text, check }
    }

    /// The check it says.
    fn read(&self, m: &Model, kind: Kind) -> Result<Check, String> {
        let was = &self.check;
        let number = |text: &str, was: Option<f64>| -> Result<Option<f64>, String> {
            let text = text.trim();
            if text.is_empty() || was.is_some_and(|x| typed_as(m, kind, x) == text) {
                return Ok(if text.is_empty() { None } else { was });
            }
            cells::typed(m, kind, &json!(text)).map(|v| v.as_f64())
        };
        let mut out = Check { field: was.field.clone(), rule: was.rule, message: was.message.clone(), ..Check::default() };
        match was.rule {
            Rule::Range => (out.min, out.max) = (number(&self.min, was.min)?, number(&self.max, was.max)?),
            Rule::OneOf => {
                let parts = self.text.split(';').map(str::trim).filter(|x| !x.is_empty());
                out.values = parts.map(|x| cells::typed(m, kind, &json!(x))).collect::<Result<_, _>>()?;
            }
            Rule::Formula => out.formula = Some(self.text.trim().to_string()),
            Rule::Required | Rule::Unique => {}
        }
        Ok(out)
    }
}

/// A line of the list of what changed.
enum Line<'a> {
    Title(String),
    Row(&'a Value),
}

fn lines(report: &Value) -> Vec<Line<'_>> {
    let list = |key: &str| report[key].as_array().map_or(&[][..], Vec::as_slice);
    let n = |key: &str| report["counts"][key].as_u64().unwrap_or(0).to_string();
    let mut out = Vec::new();
    for (key, title) in
        [("changed", msg!("Changed rows: {}")), ("added", msg!("New rows: {}")), ("removed", msg!("Rows that are gone: {}"))]
    {
        if !list(key).is_empty() {
            out.push(Line::Title(tf(title, &[&n(key)])));
            out.extend(list(key).iter().map(Line::Row));
        }
    }
    for (key, title) in [("columns_added", msg!("New columns: {}")), ("columns_removed", msg!("Columns that are gone: {}"))] {
        let names: Vec<&str> = list(key).iter().filter_map(Value::as_str).map(t).collect();
        if !names.is_empty() {
            out.push(Line::Title(tf(title, &[&names.join(", ")])));
        }
    }
    out
}

const LINE: f32 = 22.0;

impl BimApp {
    /// The bar's Check and Compare menus, and what they found: how many cells fail, and how many rows changed.
    /// The schedule on screen, as the commands name it.
    fn schedule_named(&self) -> Value {
        let id = self.shown_schedule().and_then(|(id, _)| id);
        id.map_or_else(|| json!(self.view_name(self.sheet)), |id| json!(id))
    }

    /// The tab's Check list: what its cells are held to.
    pub(super) fn check_items(&mut self, ui: &mut Ui, sc: &Schedule) {
        let schedule = self.schedule_named();
        if ui.button(t(msg!("Checks…"))).on_hover_text(t(msg!("What its cells are held to"))).clicked() {
            ui.close();
            self.open_checks(schedule.clone(), sc);
        }
        let mut on = sc.checks_on_sheet;
        if ui.add_enabled(!sc.checks.is_empty(), egui::Checkbox::new(&mut on, t(msg!("Mark Problems on Sheets")))).changed() {
            ui.close();
            self.run("schedule_check", json!({"schedule": schedule, "on_sheet": on}));
        }
    }

    /// The tab's Compare list: snapshots, and another file of the project.
    pub(super) fn compare_items(&mut self, ui: &mut Ui, sc: &Schedule) {
        let schedule = self.schedule_named();
        self.compare_menu(ui, &schedule, sc);
    }

    /// The bar's say of the cells that fail a check and of what changed since the snapshot, each a button to it.
    pub(super) fn check_status(&mut self, ui: &mut Ui, sc: &Schedule, view: &mut View, table: Option<&Table>, asked: &mut Asked) {
        let schedule = self.schedule_named();
        let marks = view.marks.clone();
        let Some(marks) = marks else { return };
        if !marks.problems.is_empty() {
            let text = RichText::new(tf(msg!("Problems: {}"), &[&marks.problems.len().to_string()])).color(pal().error);
            if ui.button(text).on_hover_text(t(msg!("Go to the next one"))).clicked()
                && let Some(table) = table
            {
                let now = view.at.map(|(r, c)| (r, Some(c)));
                // What is shown may be fewer rows than the table has; all of them, for the one gone to.
                let next = marks.problems.iter().find(|p| now.is_none_or(|now| (p.row, p.column.or(Some(0))) > now));
                if let Some(p) = next.or(marks.problems.first()) {
                    view.selected_only = false;
                    view.go((p.row, p.column.unwrap_or(0)), false);
                    asked.pick = table.ids.get(p.row).map(|ids| (ids.clone(), Modifiers::NONE));
                }
            }
        }
        if let (Some(found), Some((name, _))) = (&marks.since, snapshot::of_schedule(&self.session.model, sc)) {
            let changed = found.rows.iter().filter(|r| **r != Stand::Same).count() + found.removed.len();
            let (name, text) = (name.to_string(), tf(msg!("Changed since {}: {}"), &[name, &changed.to_string()]));
            if ui.button(text).on_hover_text(t(msg!("List what changed"))).clicked() {
                self.list_changes(json!({"schedule": schedule, "snapshot": name}));
            }
        }
    }

    fn compare_menu(&mut self, ui: &mut Ui, schedule: &Value, sc: &Schedule) {
        let tip = msg!("Keep what the schedules say now, under an issue's name, to compare with later");
        if ui.button(t(msg!("Take Snapshot…"))).on_hover_text(t(tip)).clicked() {
            ui.close();
            self.schedule_dialogs.keep = Some(Keep {
                schedule: schedule.clone(),
                name: String::new(),
                note: String::new(),
                all: true,
                rename: None,
                error: String::new(),
            });
        }
        let model = Arc::clone(&self.session.model);
        let with = sc.compared.as_ref().map(|c| c.with);
        if !model.schedule_snapshots.is_empty() {
            ui.separator();
        }
        for (name, s) in &model.schedule_snapshots {
            let marked = with == Some(s.guid);
            let label = format!("{name}  {}", s.taken);
            let hold = s.tables.iter().any(|x| x.of == sc.category());
            ui.menu_button(RichText::new(label).strong_if(marked), |ui| {
                if !s.note.is_empty() {
                    ui.label(RichText::new(&s.note).color(pal().muted));
                }
                if ui.add_enabled(hold, egui::Button::new(t(msg!("List What Changed Since…")))).clicked() {
                    ui.close();
                    self.list_changes(json!({"schedule": schedule, "snapshot": name}));
                }
                if ui.add_enabled(hold, egui::Button::new(t(msg!("Mark What Changed Since"))).selected(marked)).clicked() {
                    ui.close();
                    let mark = if marked { "none" } else { "screen" };
                    self.run("schedule_compare", json!({"schedule": schedule, "snapshot": name, "mark": mark}));
                }
                ui.separator();
                if ui.button(t(msg!("Rename Snapshot…"))).clicked() {
                    ui.close();
                    self.schedule_dialogs.keep = Some(Keep {
                        schedule: schedule.clone(),
                        name: name.clone(),
                        note: s.note.clone(),
                        all: false,
                        rename: Some(name.clone()),
                        error: String::new(),
                    });
                }
                if ui.button(t(msg!("Delete Snapshot"))).clicked() {
                    ui.close();
                    self.run("schedule_snapshot", json!({"name": name, "delete": true}));
                }
            });
        }
        ui.separator();
        if let Some((name, _)) = snapshot::of_schedule(&model, sc) {
            let mut on = sc.compared.as_ref().is_some_and(|c| c.on_sheet);
            if ui.checkbox(&mut on, t(msg!("Mark Changes on Sheets"))).changed() {
                ui.close();
                let mark = if on { "sheet" } else { "screen" };
                self.run("schedule_compare", json!({"schedule": schedule, "snapshot": name, "mark": mark}));
            }
            if ui.button(t(msg!("Stop Marking Changes"))).clicked() {
                ui.close();
                self.run("schedule_compare", json!({"schedule": schedule, "mark": "none"}));
            }
        }
        let tip = msg!("What changed from the same schedule in another file of the project");
        if ui.button(t(msg!("Compare with a Project File…"))).on_hover_text(t(tip)).clicked() {
            ui.close();
            let dialog = rfd::AsyncFileDialog::new().add_filter("BIMCraft", &["bimc", "bimcraft", "bimb"]);
            let (ctx, schedule) = (ui.ctx().clone(), schedule.clone());
            self.ask_file(&ctx, dialog, false, move |app, path| app.compare_with_file(&path, &schedule));
        }
    }

    pub(crate) fn compare_with_file(&mut self, path: &Path, schedule: &Value) {
        self.list_changes(json!({"schedule": schedule, "path": path.to_string_lossy()}));
    }

    fn list_changes(&mut self, p: Value) {
        if let Some(report) = self.run("schedule_compare", p) {
            self.schedule_dialogs.changes = Some(Changes { report });
        }
    }

    fn open_checks(&mut self, schedule: Value, sc: &Schedule) {
        let m = &self.session.model;
        let every = schedule::fields(m, &sc.category());
        let kind = |f: &schedule::Field| match f.formula {
            Some(_) => f.kind.unwrap_or_default(),
            None => every.iter().find(|(n, _)| *n == f.name).map_or(Kind::Text, |(_, k)| *k),
        };
        let mut fields: Vec<(String, Kind)> = schedule::fields_of(sc).iter().map(|f| (f.name.clone(), kind(f))).collect();
        let more: Vec<(String, Kind)> = every.iter().filter(|(n, _)| !fields.iter().any(|(x, _)| x == n)).cloned().collect();
        fields.extend(more);
        let holds = |name: &str| fields.iter().find(|(n, _)| n == name).map_or(Kind::Text, |(_, k)| *k);
        let lines = sc.checks.iter().map(|c| Written::of(m, c.clone(), holds(&c.field))).collect();
        self.schedule_dialogs.checks = Some(Checks { schedule, lines, fields, on_sheet: sc.checks_on_sheet, error: String::new() });
    }

    pub(crate) fn schedule_check_windows(&mut self, ctx: &Context) {
        self.checks_window(ctx);
        self.snapshot_window(ctx);
        self.changes_window(ctx);
        self.schedule_tab_windows(ctx);
    }

    fn checks_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.schedule_dialogs.checks.take() else { return };
        let (mut ok, mut close) = (false, false);
        let r = Modal::new(UiId::unique("schedule-checks"), t("Schedule Checks"))
            .icon(crate::icons::Icon::Schedule)
            .width(820.0)
            .min_height(360.0)
            .show(ctx, |ui| {
                popup::body(ui, |ui| {
                    ui.label(RichText::new(t(msg!("Cells that fail a check are marked in the schedule."))).color(pal().muted));
                    ui.add_space(4.0);
                    let height = (popup::body_room(ui) - 130.0).clamp(LINE * 6.0, 400.0);
                    ScrollArea::vertical().id_salt("schedule-checks").max_height(height).auto_shrink([false, true]).show(ui, |ui| {
                        let mut gone = None;
                        for (i, line) in d.lines.iter_mut().enumerate() {
                            ui.push_id(i, |ui| {
                                if check_line(ui, i, line, &d.fields) {
                                    gone = Some(i);
                                }
                            });
                        }
                        if let Some(i) = gone {
                            d.lines.remove(i);
                        }
                        let room = d.lines.len() < check::MAX_CHECKS;
                        if ui.add_enabled(room, egui::Button::new(t(msg!("Add Check")))).clicked() {
                            let field = d.fields.first().map(|(n, _)| n.clone()).unwrap_or_default();
                            let check = Check { field, ..Check::default() };
                            d.lines.push(Written { check, min: String::new(), max: String::new(), text: String::new() });
                        }
                    });
                    ui.add_space(4.0);
                    ui.checkbox(&mut d.on_sheet, t(msg!("Mark Problems on Sheets")));
                    if !d.error.is_empty() {
                        ui.label(RichText::new(d.error.as_str()).color(pal().error));
                    }
                });
                popup::footer(ui, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        close = ui.button(t("Cancel")).clicked();
                        ok = ui.add(crate::popup::primary(t("OK"))).clicked();
                    });
                });
            });
        if ok {
            let m = Arc::clone(&self.session.model);
            let kind = |name: &str| d.fields.iter().find(|(n, _)| n == name).map_or(Kind::Text, |(_, k)| *k);
            let read: Result<Vec<Check>, String> =
                d.lines.iter().map(|x| x.read(&m, kind(&x.check.field)).map_err(|e| format!("{}: {e}", t(&x.check.field)))).collect();
            let done = read
                .and_then(|checks| self.exec("schedule_check", &json!({"schedule": d.schedule, "checks": checks, "on_sheet": d.on_sheet})));
            match done {
                Ok(out) => {
                    let n = out["count"].as_u64().unwrap_or(0).to_string();
                    self.status = Status { text: tf(msg!("Cells that fail a check: {}."), &[&n]), error: false, folders: Vec::new() };
                    return;
                }
                Err(e) => d.error = e,
            }
        }
        if !close && !r.should_close() {
            self.schedule_dialogs.checks = Some(d);
        }
    }

    fn snapshot_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.schedule_dialogs.keep.take() else { return };
        let (mut ok, mut close) = (false, false);
        let title = if d.rename.is_some() { msg!("Rename Snapshot") } else { msg!("Take Snapshot") };
        let r = Modal::new(UiId::unique("schedule-snapshot"), t(title)).icon(crate::icons::Icon::Schedule).width(420.0).show(ctx, |ui| {
            popup::body(ui, |ui| {
                let written = |ui: &mut Ui, label: &str, text: &mut String| {
                    ui.horizontal(|ui| {
                        let l = ui.label(tf("{}:", &[t(label)]));
                        ui.add(TextEdit::singleline(text).desired_width(280.0)).labelled_by(l.id);
                    });
                };
                written(ui, msg!("Snapshot Name"), &mut d.name);
                if d.rename.is_none() {
                    written(ui, msg!("Note"), &mut d.note);
                    ui.add_space(4.0);
                    ui.radio_value(&mut d.all, true, t(msg!("All the project's schedules")));
                    ui.radio_value(&mut d.all, false, t(msg!("This schedule")));
                }
                if !d.error.is_empty() {
                    ui.label(RichText::new(d.error.as_str()).color(pal().error));
                }
            });
            popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    close = ui.button(t("Cancel")).clicked();
                    ok = ui.add_enabled(!d.name.trim().is_empty(), crate::popup::primary(t("OK"))).clicked();
                });
            });
        });
        if ok {
            let p = match &d.rename {
                Some(was) => json!({"name": was, "rename": d.name}),
                None => {
                    let mut p = json!({"name": d.name, "note": d.note});
                    if !d.all || !self.session.model.elements.values().any(|e| matches!(e, bimcraft_core::model::Element::Schedule(_))) {
                        p["schedules"] = json!([d.schedule]);
                    }
                    p
                }
            };
            match self.exec("schedule_snapshot", &p) {
                Ok(_) => return,
                Err(e) => d.error = e,
            }
        }
        if !close && !r.should_close() {
            self.schedule_dialogs.keep = Some(d);
        }
    }

    fn changes_window(&mut self, ctx: &Context) {
        let Some(d) = self.schedule_dialogs.changes.take() else { return };
        let mut close = false;
        let mut pick: Option<Vec<Id>> = None;
        let lines = lines(&d.report);
        let word = |key: &str| d.report[key].as_str().unwrap_or_default();
        let r = Modal::new(UiId::unique("schedule-changes"), t("What Changed"))
            .icon(crate::icons::Icon::Schedule)
            .width(720.0)
            .min_height(380.0)
            .show(ctx, |ui| {
                popup::body(ui, |ui| {
                    let said = tf(msg!("{} compared with {}"), &[word("schedule"), word("from")]);
                    ui.add(Label::new(RichText::new(said).color(pal().muted)).truncate());
                    ui.separator();
                    if lines.is_empty() {
                        ui.label(t(msg!("Nothing changed.")));
                    }
                    let height = (popup::body_room(ui) - 90.0).clamp(LINE * 4.0, 460.0);
                    ScrollArea::vertical().id_salt("schedule-changes").max_height(height).auto_shrink([false, true]).show_rows(
                        ui,
                        LINE,
                        lines.len(),
                        |ui, range| {
                            for line in lines.get(range).into_iter().flatten() {
                                match line {
                                    Line::Title(text) => {
                                        ui.horizontal(|ui| ui.add(Label::new(RichText::new(text).strong()).truncate()));
                                    }
                                    Line::Row(v) => {
                                        if self.change_line(ui, v) {
                                            pick = Some(self.of_change(v));
                                        }
                                    }
                                }
                            }
                        },
                    );
                });
                popup::footer(ui, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| close = ui.button(t("Close")).clicked());
                });
            });
        // The elements of a row are picked by a click on it, which shows them in the schedule under the window.
        if let Some(ids) = pick {
            if !ids.is_empty() {
                self.pending_pick = Some((ids, Modifiers::NONE));
            }
            return;
        }
        if !close && !r.should_close() {
            self.schedule_dialogs.changes = Some(d);
        }
    }

    /// The elements of a line of what changed that the project has.
    fn of_change(&self, v: &Value) -> Vec<Id> {
        let all = v["elements"].as_array().map_or(&[][..], Vec::as_slice);
        all.iter().filter_map(|g| self.session.model.elements.id(bimcraft_core::ids::Guid::parse(g.as_str()?)?)).collect()
    }

    /// A row that changed: its name, and for a changed cell its field, what it said and what it says. Whether it was clicked.
    fn change_line(&self, ui: &mut Ui, v: &Value) -> bool {
        let row = v["row"].as_str().unwrap_or_default();
        let row = if row.is_empty() { "—" } else { row };
        let text = match v["field"].as_str() {
            Some(field) => {
                let (was, now) = (self.review_value(v, "was"), self.review_value(v, "now"));
                let said = |x: String| if x.is_empty() { t(msg!("empty")).to_string() } else { x };
                format!("{row}    {}:  {}  →  {}", t(field), said(was), said(now))
            }
            None => row.to_string(),
        };
        let there = !self.of_change(v).is_empty();
        ui.horizontal(|ui| {
            ui.add_space(14.0);
            ui.add_enabled(there, egui::Button::new(text).frame(false).truncate()).clicked()
        })
        .inner
    }
}

/// One check as it is written. Whether it is to go.
fn check_line(ui: &mut Ui, i: usize, line: &mut Written, fields: &[(String, Kind)]) -> bool {
    let named = |r: egui::Response, what: &str, text: &str| {
        let label = tf(what, &[&(i + 1).to_string()]);
        r.widget_info(|| WidgetInfo { label: Some(label.clone()), ..WidgetInfo::text_edit(true, "", text, "") });
    };
    ui.horizontal(|ui| {
        let kind = fields.iter().find(|(n, _)| *n == line.check.field).map_or(Kind::Text, |(_, k)| *k);
        ComboBox::from_id_salt("field").selected_text(t(&line.check.field)).width(150.0).show_ui(ui, |ui| {
            for (name, _) in fields {
                ui.selectable_value(&mut line.check.field, name.clone(), t(name));
            }
        });
        ComboBox::from_id_salt("rule").selected_text(t(rule_name(line.check.rule))).width(120.0).show_ui(ui, |ui| {
            for rule in Rule::ALL {
                // Only what counts has a range.
                let can = rule != Rule::Range || !(kind.worded() || kind == Kind::YesNo);
                ui.add_enabled_ui(can, |ui| ui.selectable_value(&mut line.check.rule, rule, t(rule_name(rule))));
            }
        });
        // One width whatever the rule asks, so the messages line up.
        let size = vec2(236.0, ui.spacing().interact_size.y);
        ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_width(size.x);
            let gap = ui.spacing().item_spacing.x;
            match line.check.rule {
                Rule::Range => {
                    let end = (size.x - gap) / 2.0;
                    let r = ui.add_sized(vec2(end, size.y), TextEdit::singleline(&mut line.min).hint_text(t(msg!("From"))));
                    named(r, msg!("From, check {}"), &line.min);
                    let r = ui.add_sized(vec2(end, size.y), TextEdit::singleline(&mut line.max).hint_text(t(msg!("Up to"))));
                    named(r, msg!("Up to, check {}"), &line.max);
                }
                Rule::OneOf => {
                    let hint = t(msg!("Values; with; semicolons"));
                    let r = ui.add_sized(size, TextEdit::singleline(&mut line.text).hint_text(hint));
                    named(r, msg!("Values, check {}"), &line.text);
                }
                Rule::Formula => {
                    let r = ui.add_sized(size, TextEdit::singleline(&mut line.text).hint_text("Width >= 800"));
                    named(r, msg!("Formula, check {}"), &line.text);
                }
                Rule::Required | Rule::Unique => {}
            }
        });
        let mut message = line.check.message.clone().unwrap_or_default();
        let r = ui.add(TextEdit::singleline(&mut message).desired_width(180.0).hint_text(t(msg!("Message (optional)"))));
        named(r, msg!("Message, check {}"), &message);
        line.check.message = (!message.trim().is_empty()).then_some(message);
        ui.button(t(msg!("Remove"))).clicked()
    })
    .inner
}

trait StrongIf {
    fn strong_if(self, on: bool) -> Self;
}

impl StrongIf for RichText {
    fn strong_if(self, on: bool) -> RichText {
        if on { self.strong() } else { self }
    }
}
