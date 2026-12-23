//! The Revisions window (View > Sheet Composition > Revisions): the project's list, a row for each revision, typed into where it
//! stands. Every change is a command of its own (`revision`, `revision_move`, `revision_merge`…), so each is a step of Undo, and
//! an issued row is read only until its Issued is cleared. Under the list, what the picked row can do and the sheets it is on;
//! at the foot, what all of them share: the numberings and the clouds' arcs on paper. Also the pickers of a revision which the
//! cloud tool's Options Bar and a cloud's Properties have.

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
    /// The row picked.
    pub(crate) current: Option<Guid>,
    /// The cell being typed into, and what is typed there.
    typed: Option<(Guid, &'static str, String)>,
    /// The arcs' length as typed.
    arc: Option<String>,
    /// The numbering being changed, by the name it has and as typed; an empty first name, a new one.
    numbering: Option<(String, String, Numbering, String)>,
    error: Option<String>,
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
        (true, true) => tf("Revision {}", &[&(i + 1).to_string()]),
    }
}

/// A cloud's revision in Properties: a drop-down of those not issued; the GUID picked.
pub(crate) fn combo(ui: &mut Ui, salt: (Id, &str), label: UiId, m: &Model, now: Option<Guid>) -> Option<Value> {
    let numbers = m.revision_numbers();
    let shown = now.and_then(|g| m.revision(g)).map(|(i, _)| named(m, &numbers, i)).unwrap_or_default();
    let mut picked = None;
    let c = ComboBox::from_id_salt(salt).selected_text(shown).width(ui.available_width()).truncate().show_ui(ui, |ui| {
        for (i, r) in m.revisions.iter().enumerate().filter(|(_, r)| !r.issued || Some(r.guid) == now) {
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
    let open = |g: Guid| m.revision(g).filter(|(_, r)| !r.issued);
    let on = now.filter(|g| open(*g).is_some()).or_else(|| m.open_revision());
    let shown = on.and_then(open).map_or_else(|| t("New revision").to_string(), |(i, _)| named(m, &numbers, i));
    let mut list = false;
    let c = ComboBox::from_id_salt("cloud-revision").selected_text(shown).width(180.0).truncate().show_ui(ui, |ui| {
        for (i, r) in m.revisions.iter().enumerate().filter(|(_, r)| !r.issued) {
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
        Count::Numbers => msg!("1, 2, 3"),
        Count::Letters => msg!("A, B, C"),
        Count::List => msg!("A list of my own"),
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

/// Today's date as the project would type it: month first where it is in feet or inches.
fn today(m: &Model) -> String {
    let (y, month, d) = bimcraft_core::titleblock::today_civil();
    if m.units.imperial() { format!("{month}/{d}/{y}") } else { bimcraft_core::titleblock::date(m.language, y, month, d) }
}

/// A numbering's command: `was` its name, `name` the one typed and `values` its list as typed.
fn numbering_params(was: &str, name: &str, n: &Numbering, values: &str) -> Value {
    let list: Vec<&str> = values.split(',').map(str::trim).filter(|v| !v.is_empty()).collect();
    let mut p = json!({
        "name": if was.is_empty() { name } else { was }, "count": key_of(&Count::ALL, n.count), "start": n.start, "digits": n.digits,
        "prefix": n.prefix, "suffix": n.suffix, "skip": n.skip, "values": list,
    });
    if !was.is_empty() && was != name {
        p["rename"] = json!(name);
    }
    p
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
        let r = Modal::new(UiId::unique("revisions"), t("Revisions")).width(900.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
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
                    if cmd == "revision_numbering" {
                        d.numbering = None;
                    }
                    if let Some(g) = v["guid"].as_str().and_then(Guid::parse) {
                        d.current = Some(g);
                    }
                }
                Err(e) => d.error = Some(e),
            }
        }
        if !(close || r.should_close()) {
            self.revisions = Some(d);
        }
    }
}

impl Dialog {
    /// The list, a row for each revision, and New Revision under it.
    fn list(&mut self, ui: &mut Ui, m: &Model, run: &mut Vec<(&'static str, Value)>) {
        let numbers = m.revision_numbers();
        egui::ScrollArea::vertical().id_salt("revision-list").max_height(LIST).show(ui, |ui| {
            Grid::new("revision-rows").num_columns(8).spacing([8.0, 6.0]).striped(true).show(ui, |ui| {
                let head = |ui: &mut Ui, text: &str| ui.label(RichText::new(t(text)).color(pal().muted));
                head(ui, msg!("Order"));
                for (key, name, _) in TEXTS {
                    if key == "issued_to" {
                        head(ui, msg!("Issued"));
                    }
                    head(ui, name);
                }
                head(ui, msg!("Show"));
                ui.end_row();
                for (i, r) in m.revisions.iter().enumerate() {
                    let on = self.current == Some(r.guid);
                    let place = (i + 1).to_string();
                    let pick = ui.selectable_label(on, &place);
                    let said = tf("Revision {}", &[&place]);
                    pick.widget_info(|| WidgetInfo::selected(Role::Button, true, on, &said));
                    if pick.clicked() {
                        self.current = Some(r.guid);
                    }
                    for (key, name, width) in TEXTS {
                        if key == "issued_to" {
                            let mut issued = r.issued;
                            let c = ui.checkbox(&mut issued, "");
                            let named = format!("{} {place}", t("Issued"));
                            c.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, issued, &named));
                            if c.changed() {
                                self.current = Some(r.guid);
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
                            self.current = Some(r.guid);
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
        if m.revisions.is_empty() {
            ui.label(RichText::new(t("No revisions yet. The first cloud you draw starts one too.")).color(pal().muted));
        }
        if ui.button(t("New Revision")).clicked() {
            run.push(("revision", json!({"date": today(m)})));
        }
    }

    /// What the picked row can do, how it is numbered and the sheets it is on.
    fn picked(&mut self, ui: &mut Ui, m: &Model, run: &mut Vec<(&'static str, Value)>) {
        let Some((i, r)) = self.current.and_then(|g| m.revision(g)) else { return };
        let numbers = m.revision_numbers();
        let last = m.revisions.len();
        ui.horizontal(|ui| {
            ui.label(RichText::new(named(m, &numbers, i)).strong());
            for (text, can, to) in [(msg!("Move Up"), i > 0, i), (msg!("Move Down"), i + 1 < last, i + 2)] {
                if ui.add_enabled(can && !r.issued, egui::Button::new(t(text))).clicked() {
                    run.push(("revision_move", json!({"id": r.guid, "to": to})));
                }
            }
            let merges = [
                (
                    msg!("Merge Up"),
                    msg!("Its clouds and sheets go to the revision above, whose words are kept; this row goes"),
                    i.checked_sub(1).and_then(|k| m.revisions.get(k)),
                ),
                (
                    msg!("Merge Down"),
                    msg!("Its clouds and sheets go to the revision below, whose words are kept; this row goes"),
                    m.revisions.get(i + 1),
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
            let clouded = m.revision_clouded(r.guid);
            let tip = if r.issued {
                t("It is issued: clear Issued first")
            } else if clouded {
                t("It has clouds: delete them, or merge it into another")
            } else {
                ""
            };
            // Apart from the rest: the others can be taken for each other, never for this.
            ui.add_space(24.0);
            let b = ui.add_enabled(!r.issued && !clouded, egui::Button::new(t("Delete")));
            if b.clicked() {
                run.push(("revision_delete", json!({"id": r.guid})));
            }
            if !tip.is_empty() {
                b.on_disabled_hover_text(tip);
            }
        });
        ui.horizontal(|ui| {
            let l = ui.label(t("This revision's numbers"));
            let none = t("No number").to_string();
            let said = |name: &str| m.revision_numberings.get(name).map_or(String::new(), |n| format!("{name} ({})", sample(n)));
            let shown = r.numbering.as_deref().map_or(none.clone(), said);
            ui.add_enabled_ui(!r.issued, |ui| {
                let c = ComboBox::from_id_salt("revision-numbered").selected_text(shown).width(220.0).show_ui(ui, |ui| {
                    for name in m.revision_numberings.keys() {
                        if ui.selectable_label(r.numbering.as_ref() == Some(name), said(name)).clicked() {
                            run.push(("revision", json!({"id": r.guid, "numbering": name})));
                        }
                    }
                    if ui.selectable_label(r.numbering.is_none(), &none).clicked() {
                        run.push(("revision", json!({"id": r.guid, "numbering": null})));
                    }
                });
                c.response.labelled_by(l.id);
            });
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
            let mut rest: Vec<(String, Guid)> =
                m.sheets().into_iter().map(|id| m.guid(id)).filter(|g| !on.contains(g)).filter_map(named).collect();
            rest.sort();
            let add = ui.add_enabled(!r.issued && !rest.is_empty(), egui::Button::new(t("Add to Sheet…")));
            egui::Popup::menu(&add).show(|ui| {
                egui::ScrollArea::vertical().max_height(LIST).show(ui, |ui| {
                    for (name, g) in &rest {
                        if ui.selectable_label(false, name).clicked() {
                            run.push(("revision", json!({"id": r.guid, "add_to": [g]})));
                        }
                    }
                });
            });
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
            let styles = ui.button(t("Numbering Styles…")).on_hover_text(t("The ways of numbering this project has, and new ones"));
            egui::Popup::menu(&styles).show(|ui| {
                for (name, n) in &m.revision_numberings {
                    if ui.selectable_label(false, format!("{name} ({})", sample(n))).clicked() {
                        self.numbering = Some((name.clone(), name.clone(), n.clone(), n.values.join(", ")));
                    }
                }
                ui.separator();
                if ui.button(t("New Numbering…")).clicked() {
                    self.numbering = Some(Default::default());
                }
            });
        });
        let Some((was, name, n, values)) = &mut self.numbering else { return };
        let mut done = false;
        ui.group(|ui| {
            Grid::new("revision-numbering").num_columns(4).spacing([10.0, 6.0]).show(ui, |ui| {
                let text = |ui: &mut Ui, label: &str, v: &mut String, width: f32| {
                    let l = ui.label(t(label));
                    ui.add(TextEdit::singleline(v).desired_width(width)).labelled_by(l.id);
                };
                text(ui, msg!("Numbering Name"), name, 160.0);
                let l = ui.label(t("Counts"));
                let c = ComboBox::from_id_salt("revision-count").selected_text(t(count_name(n.count))).width(160.0).show_ui(ui, |ui| {
                    for (_, c) in Count::ALL {
                        ui.selectable_value(&mut n.count, c, t(count_name(c)));
                    }
                });
                c.response.labelled_by(l.id);
                ui.end_row();
                text(ui, msg!("Before It"), &mut n.prefix, 80.0);
                text(ui, msg!("After It"), &mut n.suffix, 80.0);
                ui.end_row();
                match n.count {
                    Count::List => text(ui, msg!("Values, by commas"), values, 260.0),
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
            ui.horizontal(|ui| {
                if ui.button(t("Save Numbering")).clicked() {
                    run.push(("revision_numbering", numbering_params(was, name.trim(), n, values)));
                }
                let used = m.revisions.iter().any(|r| r.numbering.as_ref() == Some(was));
                if ui.add_enabled(!was.is_empty() && !used, egui::Button::new(t("Delete Numbering"))).clicked() {
                    run.push(("revision_numbering", json!({"name": was, "delete": true})));
                }
                done = ui.button(t("Cancel")).clicked();
            });
        });
        if done {
            self.numbering = None;
        }
    }
}
