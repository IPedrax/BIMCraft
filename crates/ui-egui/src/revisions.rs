//! The Revisions window (View > Sheet Composition > Revisions): the project's list, a row for each revision, typed into where it
//! stands. Every change is a command of its own (`revision`, `revision_move`, `revision_merge`…), so each is a step of Undo, and
//! an issued row is read only until its Issued is cleared. Under the list, what the picked rows can do (Ctrl or Cmd picks one
//! more, Shift all between) and the sheets the one picked is on; at the foot, what all of them share: the clouds' arcs on paper
//! and the numberings, in a dialog of their own ([`Sequences`]). Also the pickers of a revision which the cloud tool's Options
//! Bar and a cloud's Properties have.

use std::collections::BTreeSet;

use bimcraft_core::ids::Guid;
use bimcraft_core::model::{Id, Model};
use bimcraft_core::revisions::{Count, Numbering, Show};
use bimcraft_i18n::msg;
use egui::{Align, ComboBox, Context, Grid, Id as UiId, Layout, RichText, Role, TextEdit, Ui, WidgetInfo};
use serde_json::{Value, json};

use crate::BimApp;
use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::style::pal;

/// How tall the list is before it scrolls.
const LIST: f32 = 300.0;

mod add_to_sheets;
pub(crate) mod on_sheet;
mod systems;

/// What a row's cell holds: the command's key, the column's name and how wide it is.
const TEXTS: [(&str, &str, f32); 5] = [
    ("number", msg!("No."), 64.0),
    ("date", msg!("Date"), 90.0),
    ("description", "Description", 240.0),
    ("issued_to", msg!("Issued to"), 100.0),
    ("issued_by", msg!("Issued by"), 100.0),
];

/// The Revisions window, while it is open.
#[derive(Default)]
pub(crate) struct Dialog {
    /// The row picked, the last of them where there are several.
    pub(crate) current: Option<Guid>,
    /// The rows picked besides it.
    more: BTreeSet<Guid>,
    /// The cell being typed into, and what is typed there.
    typed: Option<(Guid, &'static str, String)>,
    /// The arcs' length as typed.
    arc: Option<String>,
    /// The Numbering dialog, while it is open over the window.
    sequences: Option<Sequences>,
    /// The revisions Delete was pressed for that have clouds: it asks first.
    asks: Option<Vec<Guid>>,
    /// Add to Sheet, while it is open over the window.
    adding: Option<add_to_sheets::Adding>,
    /// A revision system being named or deleted, over the window.
    system: Option<systems::Asked>,
    error: Option<String>,
}

/// The Numbering dialog: the project's numbering sequences, and the one being made or changed.
#[derive(Default)]
struct Sequences {
    current: Option<String>,
    edit: Option<Edit>,
    error: Option<String>,
}

/// A numbering sequence being made or changed.
#[derive(Default)]
struct Edit {
    /// The name it has; empty, it is a new one.
    was: String,
    /// The one it is a copy of.
    of: Option<String>,
    name: String,
    numbering: Numbering,
    /// Its values as typed, by commas.
    values: String,
}

/// The project's arcs on paper, as a field that is blank says it.
pub(crate) fn paper_arc(m: &Model) -> String {
    tf("{} on paper", &[&m.units.paper(m.cloud_arc)])
}

/// Revision `i` of the list as a list names it: its number and what it is.
fn named(m: &Model, numbers: &[String], i: usize) -> String {
    let Some(r) = m.revisions.get(i) else { return String::new() };
    let number = numbers.get(i).map_or("", String::as_str);
    let what = if r.description.is_empty() { r.date.as_str() } else { r.description.as_str() };
    match (number.is_empty(), what.is_empty()) {
        (false, false) => format!("{number} - {what}"),
        (false, true) => number.to_string(),
        (true, false) => what.to_string(),
        (true, true) => tf("Revision {}", &[&m.revision_sequence(i).to_string()]),
    }
}

/// A cloud's revision in Properties: a drop-down of those not issued; the GUID picked.
pub(crate) fn combo(ui: &mut Ui, salt: (Id, &str), label: UiId, m: &Model, now: Option<Guid>) -> Option<Value> {
    let numbers = m.revision_numbers();
    let shown = now.and_then(|g| m.revision(g)).map(|(i, _)| named(m, &numbers, i)).unwrap_or_default();
    let mut picked = None;
    let c = ComboBox::from_id_salt(salt).selected_text(shown).width(ui.available_width()).truncate().show_ui(ui, |ui| {
        for (i, r) in m.current_revisions().filter(|(_, r)| !r.issued || Some(r.guid) == now) {
            if ui.selectable_label(Some(r.guid) == now, named(m, &numbers, i)).clicked() && Some(r.guid) != now {
                picked = Some(json!(r.guid));
            }
        }
    });
    c.response.labelled_by(label);
    picked
}

/// The revision new clouds go on, on the Options Bar: those not issued, the last of them unless another is picked. Whether the
/// whole list was asked for.
pub(crate) fn open_combo(ui: &mut Ui, label: UiId, m: &Model, now: &mut Option<Guid>) -> bool {
    let numbers = m.revision_numbers();
    let open = |g: Guid| m.revision(g).filter(|(_, r)| !r.issued && m.is_current(r));
    let on = now.filter(|g| open(*g).is_some()).or_else(|| m.open_revision());
    let shown = on.and_then(open).map_or_else(|| t("New revision").to_string(), |(i, _)| named(m, &numbers, i));
    let mut list = false;
    let c = ComboBox::from_id_salt("cloud-revision").selected_text(shown).width(180.0).truncate().show_ui(ui, |ui| {
        for (i, r) in m.current_revisions().filter(|(_, r)| !r.issued) {
            if ui.selectable_label(Some(r.guid) == on, named(m, &numbers, i)).clicked() {
                *now = Some(r.guid);
            }
        }
        ui.separator();
        list = ui.button(t("Revisions…")).clicked();
    });
    c.response.labelled_by(label);
    list
}

fn show_name(s: Show) -> &'static str {
    match s {
        Show::CloudAndTag => msg!("Cloud and tag"),
        Show::Tag => msg!("Tag only"),
        Show::None => msg!("None"),
    }
}

fn count_name(c: Count) -> &'static str {
    match c {
        Count::Numbers => msg!("Numeric"),
        Count::Letters => msg!("Letters"),
        Count::List => msg!("Alphanumeric"),
    }
}

/// The key a command takes for `v`, one of `all`.
fn key_of<T: PartialEq + Copy>(all: &[(&'static str, T)], v: T) -> &'static str {
    all.iter().find(|(_, x)| *x == v).map_or("", |(k, _)| k)
}

/// What a numbering gives its first revisions.
fn sample(n: &Numbering) -> String {
    (0..3).filter_map(|i| n.text(i)).collect::<Vec<_>>().join(", ")
}

/// Today's date as the project would type it.
fn today(m: &Model) -> String {
    bimcraft_core::revisions::date(m, bimcraft_core::revisions::today())
}

impl Edit {
    /// The command that makes or changes it.
    fn params(&self) -> Value {
        let (n, name) = (&self.numbering, self.name.trim());
        let list: Vec<&str> = self.values.split(',').map(str::trim).filter(|v| !v.is_empty()).collect();
        let mut p = json!({
            "name": name, "count": key_of(&Count::ALL, n.count), "start": n.start, "digits": n.digits, "prefix": n.prefix,
            "suffix": n.suffix, "skip": n.skip, "values": list,
        });
        if let Some(of) = &self.of {
            p["name"] = json!(of);
            p["duplicate"] = json!(name);
        } else if !self.was.is_empty() {
            p["name"] = json!(self.was);
            if self.was != name {
                p["rename"] = json!(name);
            }
        }
        p
    }

    /// Why it can't be saved as `name`, which the command would take for a change of the one of that name.
    fn refused(&self, m: &Model) -> Option<String> {
        let name = self.name.trim();
        (self.was.is_empty() && self.of.is_none() && m.revision_numberings.contains_key(name))
            .then(|| tf("There's a numbering `{}` already", &[name]))
    }

    fn fields(&mut self, ui: &mut Ui) {
        let n = &mut self.numbering;
        Grid::new("revision-numbering").num_columns(4).spacing([10.0, 6.0]).show(ui, |ui| {
            let text = |ui: &mut Ui, label: &str, v: &mut String, width: f32| {
                let l = ui.label(t(label));
                ui.add(TextEdit::singleline(v).desired_width(width)).labelled_by(l.id);
            };
            text(ui, msg!("Numbering Name"), &mut self.name, 160.0);
            let l = ui.label(t("Type"));
            // A sequence's type is given when it is made.
            ui.add_enabled_ui(self.was.is_empty() && self.of.is_none(), |ui| {
                let c = ComboBox::from_id_salt("revision-count").selected_text(t(count_name(n.count))).width(160.0).show_ui(ui, |ui| {
                    for (_, c) in Count::ALL {
                        ui.selectable_value(&mut n.count, c, t(count_name(c)));
                    }
                });
                c.response.labelled_by(l.id).on_disabled_hover_text(t("A numbering keeps the type it was made with"));
            });
            ui.end_row();
            text(ui, msg!("Prefix"), &mut n.prefix, 80.0);
            text(ui, msg!("Suffix"), &mut n.suffix, 80.0);
            ui.end_row();
            match n.count {
                Count::List => text(ui, msg!("Values, by commas"), &mut self.values, 260.0),
                Count::Letters => {
                    text(ui, msg!("Letters Left Out"), &mut n.skip, 80.0);
                    let l = ui.label(t("Starts at"));
                    ui.add(egui::DragValue::new(&mut n.start).range(1..=1000)).labelled_by(l.id);
                }
                Count::Numbers => {
                    let l = ui.label(t("Starts at"));
                    ui.add(egui::DragValue::new(&mut n.start).range(0..=1_000_000)).labelled_by(l.id);
                    let l = ui.label(t("Digits"));
                    ui.add(egui::DragValue::new(&mut n.digits).range(1..=9)).labelled_by(l.id);
                }
            }
            ui.end_row();
        });
    }
}

impl Sequences {
    /// What it holds: the sequences with what each gives its first revisions, what the one picked can do, and the one being
    /// made or changed.
    fn body(&mut self, ui: &mut Ui, m: &Model, run: &mut Vec<(&'static str, Value)>) {
        let used = |name: &str| m.revisions.iter().filter(|r| r.numbering.as_deref() == Some(name)).count();
        let free = self.edit.is_none();
        egui::ScrollArea::vertical().id_salt("numbering-list").max_height(LIST).show(ui, |ui| {
            Grid::new("numbering-rows").num_columns(4).spacing([16.0, 6.0]).striped(true).show(ui, |ui| {
                for h in [msg!("Name"), msg!("Type"), msg!("Sample"), msg!("Revisions")] {
                    ui.label(RichText::new(t(h)).color(pal().muted));
                }
                ui.end_row();
                for (name, n) in &m.revision_numberings {
                    let on = self.current.as_ref() == Some(name);
                    if ui.add_enabled(free, egui::Button::selectable(on, name)).clicked() {
                        self.current = Some(name.clone());
                    }
                    ui.label(t(count_name(n.count)));
                    ui.label(sample(n));
                    ui.label(used(name).to_string());
                    ui.end_row();
                }
            });
        });
        ui.add_space(6.0);
        let picked = self.current.as_ref().and_then(|name| m.revision_numberings.get_key_value(name));
        ui.horizontal(|ui| {
            if ui.add_enabled(free, egui::Button::new(t("New…"))).clicked() {
                self.edit = Some(Edit::default());
            }
            let of = |name: &str, n: &Numbering| Edit {
                numbering: n.clone(),
                values: n.values.join(", "),
                name: name.into(),
                ..Edit::default()
            };
            if ui.add_enabled(free && picked.is_some(), egui::Button::new(t("Edit…"))).clicked()
                && let Some((name, n)) = picked
            {
                self.edit = Some(Edit { was: name.clone(), ..of(name, n) });
            }
            if ui.add_enabled(free && picked.is_some(), egui::Button::new(t("Duplicate…"))).clicked()
                && let Some((name, n)) = picked
            {
                let copy = (2..).map(|k| format!("{name} {k}")).find(|c| !m.revision_numberings.contains_key(c));
                self.edit = Some(Edit { of: Some(name.clone()), ..of(&copy.unwrap_or_default(), n) });
            }
            let can = free && picked.is_some_and(|(name, _)| used(name) == 0);
            let b = ui.add_enabled(can, egui::Button::new(t("Delete Numbering")));
            if b.clicked()
                && let Some((name, _)) = picked
            {
                run.push(("revision_numbering", json!({"name": name, "delete": true})));
            }
            b.on_disabled_hover_text(t("Revisions are numbered by it: give them another numbering first"));
        });
        let (mut save, mut cancel) = (false, false);
        if let Some(e) = &mut self.edit {
            ui.add_space(6.0);
            ui.group(|ui| {
                e.fields(ui);
                ui.horizontal(|ui| {
                    save = ui.button(t("Save Numbering")).clicked();
                    cancel = ui.button(t("Cancel")).clicked();
                });
            });
        }
        if save && let Some(e) = &self.edit {
            self.error = e.refused(m);
            if self.error.is_none() {
                run.push(("revision_numbering", e.params()));
            }
        }
        if cancel {
            (self.edit, self.error) = (None, None);
        }
        if let Some(e) = &self.error {
            ui.label(RichText::new(e.as_str()).color(pal().error));
        }
    }
}

impl BimApp {
    pub(crate) fn open_revisions(&mut self) {
        let m = &self.session.model;
        self.revisions = Some(Dialog { current: m.open_revision(), ..Dialog::default() });
    }

    pub(crate) fn revisions_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.revisions.take() else { return };
        let model = std::sync::Arc::clone(&self.session.model);
        let m = &*model;
        let mut run: Vec<(&'static str, Value)> = Vec::new();
        let mut close = false;
        let r =
            Modal::new(UiId::unique("revisions"), t("Revisions")).icon(crate::icons::Icon::RevisionCloud).width(1000.0).show(ctx, |ui| {
                crate::popup::body(ui, |ui| {
                    d.systems(ui, m, &mut run);
                    ui.separator();
                    d.list(ui, m, &mut run);
                    ui.add_space(6.0);
                    d.picked(ui, m, &mut run);
                    if let Some(e) = &d.error {
                        ui.label(RichText::new(e.as_str()).color(pal().error));
                    }
                    ui.separator();
                    d.shared(ui, m, &mut run);
                });
                crate::popup::footer(ui, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| close = ui.button(t("Close")).clicked());
                });
            });
        for (cmd, p) in run {
            match self.exec(cmd, &p) {
                Ok(v) => {
                    d.error = None;
                    if cmd == "revision_system" {
                        d.switched(&self.session.model);
                    }
                    if let Some(g) = v["guid"].as_str().and_then(Guid::parse) {
                        d.pick(g);
                    }
                }
                Err(e) => d.error = Some(e),
            }
        }
        if !(close || r.should_close()) {
            self.numbering_dialog(ctx, &mut d);
            self.ask_delete_revisions(ctx, &mut d);
            self.add_to_sheets(ctx, &mut d);
            self.ask_revision_system(ctx, &mut d);
            self.revisions = Some(d);
        }
    }

    /// The Numbering dialog, over the window.
    fn numbering_dialog(&mut self, ctx: &Context, d: &mut Dialog) {
        let Some(mut q) = d.sequences.take() else { return };
        let model = std::sync::Arc::clone(&self.session.model);
        let mut run: Vec<(&'static str, Value)> = Vec::new();
        let mut close = false;
        let r = Modal::new(UiId::unique("revision-numberings"), t("Numbering")).icon(crate::icons::Icon::RevisionCloud).width(640.0).show(
            ctx,
            |ui| {
                crate::popup::body(ui, |ui| q.body(ui, &model, &mut run));
                crate::popup::footer(ui, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| close = ui.button(t("Done")).clicked());
                });
            },
        );
        for (cmd, p) in run {
            match self.exec(cmd, &p) {
                Ok(v) => {
                    q.current = v["name"].as_str().map(String::from);
                    (q.edit, q.error) = (None, None);
                }
                Err(e) => q.error = Some(e),
            }
        }
        if !(close || r.should_close()) {
            d.sequences = Some(q);
        }
    }

    /// Delete's question, for revisions with clouds: they go together, or nothing does.
    fn ask_delete_revisions(&mut self, ctx: &Context, d: &mut Dialog) {
        let Some(gone) = d.asks.take() else { return };
        let m = &self.session.model;
        let numbers = m.revision_numbers();
        let names: Vec<String> = gone.iter().filter_map(|g| m.revision(*g)).map(|(i, _)| named(m, &numbers, i)).collect();
        let clouds = gone.iter().map(|g| m.clouds_of(*g, None).len()).sum::<usize>().to_string();
        let (mut yes, mut no) = (false, false);
        let r = Modal::new(UiId::unique("revision-delete"), t("Delete Revisions")).icon(crate::icons::Icon::Delete).width(460.0).show(
            ctx,
            |ui| {
                crate::popup::body(ui, |ui| {
                    for name in &names {
                        ui.label(RichText::new(name).strong());
                    }
                    ui.add_space(4.0);
                    ui.label(tf("Revision clouds deleted with them: {}, and their tags.", &[&clouds]));
                    ui.label(RichText::new(t("Undo brings it back.")).color(pal().muted));
                });
                crate::popup::footer(ui, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        no = ui.button(t("Cancel")).clicked();
                        yes = ui.button(t("Delete Revisions and Clouds")).clicked();
                    });
                });
            },
        );
        if yes {
            d.error = self.exec("revision_delete", &json!({"ids": gone, "clouds": true})).err();
        } else if !(no || r.should_close()) {
            d.asks = Some(gone);
        }
    }
}

impl Dialog {
    /// Revision `g` the only one picked.
    fn pick(&mut self, g: Guid) {
        self.current = Some(g);
        self.more.clear();
    }

    /// Row `g` clicked, with `keys` held: Ctrl or Cmd picks it too, or no more; Shift, every row from the last picked to it.
    fn click(&mut self, m: &Model, g: Guid, keys: egui::Modifiers) {
        let place = |g: Guid| m.revision(g).map(|(i, _)| i);
        if keys.shift
            && let Some((a, b)) = self.current.and_then(place).zip(place(g))
        {
            let between = m.current_revisions().filter(|(i, _)| (a.min(b)..=a.max(b)).contains(i)).map(|(_, r)| r.guid);
            self.more = between.filter(|x| Some(*x) != self.current).collect();
        } else if keys.command {
            if self.more.remove(&g) {
            } else if self.current == Some(g) {
                self.current = self.more.pop_last();
            } else {
                self.more.extend(self.current.replace(g));
            }
        } else {
            self.pick(g);
        }
    }

    fn is_picked(&self, g: Guid) -> bool {
        self.current == Some(g) || self.more.contains(&g)
    }

    /// The list, a row for each revision, and New Revision under it.
    fn list(&mut self, ui: &mut Ui, m: &Model, run: &mut Vec<(&'static str, Value)>) {
        let numbers = m.revision_numbers();
        egui::ScrollArea::vertical().id_salt("revision-list").max_height(LIST).show(ui, |ui| {
            Grid::new("revision-rows").num_columns(9).spacing([8.0, 6.0]).striped(true).show(ui, |ui| {
                let head = |ui: &mut Ui, text: &str| ui.label(RichText::new(t(text)).color(pal().muted));
                head(ui, msg!("Order"));
                for (key, name, _) in TEXTS {
                    match key {
                        "date" => _ = head(ui, msg!("Numbering")),
                        "issued_to" => _ = head(ui, msg!("Issued")),
                        _ => {}
                    }
                    head(ui, name);
                }
                head(ui, msg!("Show"));
                ui.end_row();
                for (n, (i, r)) in m.current_revisions().enumerate() {
                    let on = self.is_picked(r.guid);
                    let place = (n + 1).to_string();
                    let pick = ui.selectable_label(on, &place);
                    let said = tf("Revision {}", &[&place]);
                    pick.widget_info(|| WidgetInfo::selected(Role::Button, true, on, &said));
                    if pick.clicked() {
                        self.click(m, r.guid, ui.input(|i| i.modifiers));
                    }
                    for (key, name, width) in TEXTS {
                        if key == "date" {
                            numbered_cell(ui, m, r, &place, run);
                        }
                        if key == "issued_to" {
                            let mut issued = r.issued;
                            let c = ui.checkbox(&mut issued, "");
                            let named = format!("{} {place}", t("Issued"));
                            c.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, issued, &named));
                            if c.changed() {
                                self.pick(r.guid);
                                run.push(("revision", json!({"id": r.guid, "issued": issued})));
                            }
                        }
                        let now = match key {
                            "number" => r.number.as_deref().unwrap_or_default(),
                            "date" => &r.date,
                            "description" => &r.description,
                            "issued_to" => &r.issued_to,
                            _ => &r.issued_by,
                        };
                        // A number that isn't typed shows as the hint, so clearing the cell goes back to it.
                        // Numbered by sheet, each sheet has its own.
                        let hint = match key {
                            "number" if m.revisions_by_sheet && r.numbering.is_some() => t("By sheet"),
                            "number" => numbers.get(i).map_or("", String::as_str),
                            _ => "",
                        };
                        let mut text = match &self.typed {
                            Some((g, k, typed)) if *g == r.guid && *k == key => typed.clone(),
                            _ => now.to_string(),
                        };
                        // As wide as its column whatever its words: a grid's cell offers only what the row before it took.
                        let edit = TextEdit::singleline(&mut text).id_salt((r.guid, key)).hint_text(hint);
                        let size = egui::vec2(width, ui.spacing().interact_size.y);
                        let cell = ui.add_enabled_ui(!r.issued, |ui| ui.add_sized(size, edit)).inner;
                        let named = format!("{} {place}", t(name));
                        cell.widget_info(|| WidgetInfo::labeled(Role::TextInput, !r.issued, &named));
                        if cell.gained_focus() {
                            self.pick(r.guid);
                        }
                        if cell.changed() {
                            self.typed = Some((r.guid, key, text.clone()));
                        }
                        if cell.lost_focus() && self.typed.as_ref().is_some_and(|(g, k, _)| *g == r.guid && *k == key) {
                            self.typed = None;
                            if text.trim() != now {
                                let v = if key == "number" && text.trim().is_empty() { Value::Null } else { json!(text.trim()) };
                                let mut p = json!({"id": r.guid});
                                p[key] = v;
                                run.push(("revision", p));
                            }
                        }
                    }
                    ui.add_enabled_ui(!r.issued, |ui| {
                        let c = ComboBox::from_id_salt(("revision-show", r.guid)).selected_text(t(show_name(r.show))).width(110.0).show_ui(
                            ui,
                            |ui| {
                                for (key, s) in Show::ALL {
                                    if ui.selectable_label(r.show == s, t(show_name(s))).clicked() && r.show != s {
                                        run.push(("revision", json!({"id": r.guid, "show": key})));
                                    }
                                }
                            },
                        );
                        let named = format!("{} {place}", t("Show"));
                        c.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, &named));
                    });
                    ui.end_row();
                }
            });
        });
        if m.current_revisions().next().is_none() {
            ui.label(RichText::new(t("No revisions yet. The first cloud you draw starts one too.")).color(pal().muted));
        }
        if ui.button(t("New Revision")).clicked() {
            run.push(("revision", json!({"date": today(m)})));
        }
    }

    /// Delete, for `rows`: at once where none has clouds, else asked first. An issued one keeps them all.
    fn delete(&mut self, ui: &mut Ui, m: &Model, rows: &[Guid], run: &mut Vec<(&'static str, Value)>) {
        let issued = rows.iter().filter_map(|g| m.revision(*g)).any(|(_, r)| r.issued);
        // Apart from the rest: the others can be taken for each other, never for this.
        ui.add_space(24.0);
        let b = ui.add_enabled(!issued, egui::Button::new(t("Delete")));
        if b.clicked() {
            if rows.iter().any(|g| m.revision_clouded(*g)) {
                self.asks = Some(rows.to_vec());
            } else {
                run.push(("revision_delete", json!({"ids": rows})));
            }
        }
        b.on_disabled_hover_text(t("It is issued: clear Issued first"));
    }

    /// What the picked rows can do, and the sheets the one picked is on.
    fn picked(&mut self, ui: &mut Ui, m: &Model, run: &mut Vec<(&'static str, Value)>) {
        let rows: Vec<Guid> = m.current_revisions().map(|(_, r)| r.guid).filter(|g| self.is_picked(*g)).collect();
        if rows.len() > 1 {
            ui.horizontal(|ui| {
                ui.label(RichText::new(tf("{} revisions picked", &[&rows.len().to_string()])).strong());
                self.delete(ui, m, &rows, run);
            });
            return;
        }
        let Some((i, r)) = self.current.and_then(|g| m.revision(g)) else { return };
        let numbers = m.revision_numbers();
        // Its place among its own system's, and the rows beside it there.
        let own: Vec<_> = m.revisions_of(&r.system).map(|(_, r)| r).collect();
        let (at, last) = (own.iter().position(|o| o.guid == r.guid).unwrap_or(0), own.len());
        ui.horizontal(|ui| {
            ui.label(RichText::new(named(m, &numbers, i)).strong());
            for (text, can, to) in [(msg!("Move Up"), at > 0, at), (msg!("Move Down"), at + 1 < last, at + 2)] {
                if ui.add_enabled(can && !r.issued, egui::Button::new(t(text))).clicked() {
                    run.push(("revision_move", json!({"id": r.guid, "to": to})));
                }
            }
            let merges = [
                (
                    msg!("Merge Up"),
                    msg!("Its clouds and sheets go to the revision above, whose words are kept; this row goes"),
                    at.checked_sub(1).and_then(|k| own.get(k)),
                ),
                (
                    msg!("Merge Down"),
                    msg!("Its clouds and sheets go to the revision below, whose words are kept; this row goes"),
                    own.get(at + 1),
                ),
            ];
            for (text, tip, other) in merges {
                let other = other.filter(|o| !o.issued && !r.issued);
                if ui.add_enabled(other.is_some(), egui::Button::new(t(text))).on_hover_text(t(tip)).clicked()
                    && let Some(o) = other
                {
                    run.push(("revision_merge", json!({"id": r.guid, "into": o.guid})));
                }
            }
            self.delete(ui, m, &rows, run);
        });
        self.sheets(ui, m, r, run);
    }

    /// The sheets revision `r` is on, each saying why, with a cross to take it off one it was put on by hand or issued with;
    /// and Add to Sheet, for one with no cloud of it.
    fn sheets(&mut self, ui: &mut Ui, m: &Model, r: &bimcraft_core::revisions::Revision, run: &mut Vec<(&'static str, Value)>) {
        let named = |g: Guid| {
            let s = m.sheet(g)?;
            Some((if s.name.is_empty() { s.number.clone() } else { format!("{} {}", s.number, s.name) }, g))
        };
        let on = m.sheets_of_revision(r.guid);
        let mut shown: Vec<(String, Guid)> = on.iter().filter_map(|g| named(*g)).collect();
        shown.sort();
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(if shown.is_empty() { t("On no sheet yet") } else { t("On sheets") }).color(pal().muted));
            for (name, g) in &shown {
                let why = m.why_on_sheet(r.guid, *g);
                let mut said = Vec::new();
                for (is, text) in [
                    (why.cloud, msg!("It shows a cloud of this revision")),
                    (why.ticked, msg!("Added to the sheet by hand")),
                    (why.issued, msg!("Issued with this sheet")),
                ] {
                    if is {
                        said.push(t(text));
                    }
                }
                ui.label(name).on_hover_text(said.join("\n"));
                if !why.cloud && !r.issued {
                    let b = ui.small_button("×").on_hover_text(t("Take it off this sheet"));
                    let label = tf("Take off {}", &[name]);
                    b.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
                    if b.clicked() {
                        run.push(("revision", json!({"id": r.guid, "remove_from": [g]})));
                    }
                }
                // Apart from the next sheet's name.
                ui.add_space(8.0);
            }
            let rest = m.sheets().len() > on.len();
            let add = ui.add_enabled(!r.issued && rest, egui::Button::new(t("Add to Sheet…")));
            if add.clicked() {
                self.adding = Some(add_to_sheets::Adding::new(r.guid));
            }
            add.on_hover_text(t("For a sheet with a change and no cloud"));
        });
    }

    /// What every revision shares: the clouds' arcs on paper and the numberings.
    fn shared(&mut self, ui: &mut Ui, m: &Model, run: &mut Vec<(&'static str, Value)>) {
        ui.horizontal(|ui| {
            let l = ui.label(t("Cloud arcs on paper"));
            let now = m.units.paper(m.cloud_arc);
            let mut text = self.arc.clone().unwrap_or_else(|| now.clone());
            let cell = ui.add(TextEdit::singleline(&mut text).desired_width(80.0)).labelled_by(l.id);
            if cell.changed() {
                self.arc = Some(text.clone());
            }
            if cell.lost_focus() && self.arc.take().is_some() && text != now {
                match m.units.parse_paper(&text) {
                    Some(a) => run.push(("revision_settings", json!({"cloud_arc": a}))),
                    None => self.error = Some(tf("`{}` is not a length", &[text.trim()])),
                }
            }
            ui.add_space(16.0);
            let l = ui.label(t("Count revisions"));
            let ways = [(false, msg!("By project")), (true, msg!("By sheet"))];
            let shown = ways.iter().find(|(by, _)| *by == m.revisions_by_sheet).map_or("", |(_, n)| *n);
            let c = ComboBox::from_id_salt("revision-by-sheet").selected_text(t(shown)).width(110.0).show_ui(ui, |ui| {
                for (by, name) in ways {
                    if ui.selectable_label(m.revisions_by_sheet == by, t(name)).clicked() && m.revisions_by_sheet != by {
                        run.push(("revision_settings", json!({"by_sheet": by})));
                    }
                }
            });
            c.response.labelled_by(l.id).on_hover_text(t("By sheet, the first revision on every sheet is number 1"));
            ui.add_space(16.0);
            if ui.button(t("Numbering…")).on_hover_text(t("The numbering sequences this project has, and new ones")).clicked() {
                self.sequences = Some(Sequences::default());
            }
        });
    }
}

/// Which numbering sequence row `r` is numbered by, of the project's, or none.
fn numbered_cell(ui: &mut Ui, m: &Model, r: &bimcraft_core::revisions::Revision, place: &str, run: &mut Vec<(&'static str, Value)>) {
    let shown = r.numbering.as_deref().unwrap_or(t("None"));
    ui.add_enabled_ui(!r.issued, |ui| {
        let c = ComboBox::from_id_salt(("revision-numbered", r.guid)).selected_text(shown).width(120.0).truncate().show_ui(ui, |ui| {
            for (name, n) in &m.revision_numberings {
                let on = r.numbering.as_ref() == Some(name);
                if ui.selectable_label(on, format!("{name} ({})", sample(n))).clicked() && !on {
                    run.push(("revision", json!({"id": r.guid, "numbering": name})));
                }
            }
            if ui.selectable_label(r.numbering.is_none(), t("None")).clicked() && r.numbering.is_some() {
                run.push(("revision", json!({"id": r.guid, "numbering": null})));
            }
        });
        let named = format!("{} {place}", t("Numbering"));
        c.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, !r.issued, &named));
    });
}
