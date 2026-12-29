//! The Numbering dialog, over the Revisions window: the project's numbering sequences with what each gives its first revisions;
//! and over it the dialog that makes, edits or copies one, a setting to a row, which shows its numbers as they are typed. What a
//! sequence's type doesn't use is there but can't be typed in, so nothing moves as the type is picked.

use bimcraft_core::model::Model;
use bimcraft_core::revisions::{Count, Numbering};
use bimcraft_i18n::msg;
use egui::{Align, Button, Context, Grid, Id as UiId, Key, Layout, RichText, ScrollArea, TextEdit, Ui, vec2};
use serde_json::{Value, json};

use super::{Dialog, LIST, count_name, key_of, sample};
use crate::BimApp;
use crate::icons::Icon;
use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::style::pal;

/// How wide the labels' column and the fields' are.
const LABELS: f32 = 170.0;
const FIELDS: f32 = 338.0;

/// The Numbering dialog: the sequence picked, and the one being made or changed.
#[derive(Default)]
pub(super) struct Sequences {
    current: Option<String>,
    edit: Option<Edit>,
    error: Option<String>,
}

/// What a sequence is being made for.
#[derive(Clone, PartialEq, Eq)]
enum What {
    New,
    /// The one of this name changed.
    Edit(String),
    /// A copy of the one of this name.
    Copy(String),
}

/// A numbering sequence being made or changed, its numbers as typed.
struct Edit {
    what: What,
    name: String,
    numbering: Numbering,
    start: String,
    digits: String,
    /// Its values, by commas.
    values: String,
    error: Option<String>,
}

impl Edit {
    fn new(what: What, name: String, numbering: Numbering) -> Self {
        let (start, digits, values) = (numbering.start.to_string(), numbering.digits.to_string(), numbering.values.join(", "));
        Self { what, name, numbering, start, digits, values, error: None }
    }

    /// The sequence as typed, or what is wrong with it.
    fn typed(&self) -> Result<Numbering, String> {
        let count = self.numbering.count;
        let mut n = self.numbering.clone();
        let whole = |label: &str, text: &str, [least, most]: [u32; 2]| {
            let typed = text.trim().parse::<u32>().ok().filter(|x| (least..=most).contains(x));
            typed.ok_or_else(|| tf("{} is a whole number, {} to {}", &[t(label), &least.to_string(), &most.to_string()]))
        };
        // What its type doesn't use stays as it was.
        if count != Count::List {
            let least = u32::from(count == Count::Letters);
            n.start = whole(msg!("Starts at"), &self.start, [least, if count == Count::Letters { 1000 } else { 1_000_000 }])?;
        }
        if count == Count::Numbers {
            n.digits = u8::try_from(whole(msg!("Minimum Digits"), &self.digits, [1, 9])?).unwrap_or(1);
        }
        n.values = self.values.split([',', '\n']).map(str::trim).filter(|v| !v.is_empty()).map(String::from).collect();
        Ok(n)
    }

    /// The command that makes or changes it.
    fn params(&self, m: &Model) -> Result<Value, String> {
        let (n, name) = (self.typed()?, self.name.trim());
        let mut p = json!({
            "name": name, "count": key_of(&Count::ALL, n.count), "start": n.start, "digits": n.digits, "prefix": n.prefix,
            "suffix": n.suffix, "skip": n.skip, "values": n.values,
        });
        match &self.what {
            // The command would take it for a change of the one of that name.
            What::New if m.revision_numberings.contains_key(name) => return Err(tf("There's a numbering `{}` already", &[name])),
            What::New => {}
            What::Edit(was) => {
                p["name"] = json!(was);
                if was != name {
                    p["rename"] = json!(name);
                }
            }
            What::Copy(of) => {
                p["name"] = json!(of);
                p["duplicate"] = json!(name);
            }
        }
        Ok(p)
    }

    fn title(&self) -> &'static str {
        match self.what {
            What::New => msg!("New Numbering"),
            What::Edit(_) => msg!("Edit Numbering"),
            What::Copy(_) => msg!("Duplicate Numbering"),
        }
    }

    /// Its settings, one to a row. Whether Enter was pressed in one.
    fn fields(&mut self, ui: &mut Ui) -> bool {
        let mut entered = false;
        let mut text = |ui: &mut Ui, on: bool, label: &str, v: &mut String| {
            let l = ui.label(t(label));
            let field = ui.add_enabled(on, TextEdit::singleline(v).desired_width(FIELDS)).labelled_by(l.id);
            entered |= field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            ui.end_row();
        };
        let rows = |salt: &str| Grid::new(("revision-numbering", salt)).num_columns(2).min_col_width(LABELS).spacing([12.0, 10.0]);
        rows("what").show(ui, |ui| {
            text(ui, true, "Name", &mut self.name);
            // A sequence's type is given when it is made.
            for (label, c, about) in [
                (Some("Type"), Count::Numbers, msg!("1, 2, 3")),
                (None, Count::Letters, msg!("A, B, C, then AA, AB")),
                (None, Count::List, msg!("A list of values of your own")),
            ] {
                ui.label(label.map_or("", t));
                ui.add_enabled_ui(self.what == What::New, |ui| {
                    ui.horizontal(|ui| {
                        let r = ui.radio_value(&mut self.numbering.count, c, t(count_name(c)));
                        r.on_disabled_hover_text(t("A numbering keeps the type it was made with"));
                        ui.label(RichText::new(t(about)).color(pal().muted));
                    });
                });
                ui.end_row();
            }
        });
        ui.add_space(10.0);
        ui.separator();
        ui.label(RichText::new(t("Settings")).strong());
        ui.add_space(4.0);
        let (count, n) = (self.numbering.count, &mut self.numbering);
        rows("settings").show(ui, |ui| {
            text(ui, count == Count::Numbers, msg!("Minimum Digits"), &mut self.digits);
            text(ui, count != Count::List, msg!("Starts at"), &mut self.start);
            text(ui, true, msg!("Prefix"), &mut n.prefix);
            text(ui, true, msg!("Suffix"), &mut n.suffix);
            text(ui, count == Count::Letters, msg!("Letters Left Out"), &mut n.skip);
        });
        ui.add_space(10.0);
        let l = ui.label(t(msg!("Values, by commas")));
        let values = TextEdit::multiline(&mut self.values).desired_rows(3).desired_width(f32::INFINITY).hint_text("A, B, C, D");
        ui.add_enabled(count == Count::List, values).labelled_by(l.id);
        entered
    }
}

impl Sequences {
    /// The sequences, and what the one picked can do.
    fn body(&mut self, ui: &mut Ui, m: &Model, run: &mut Vec<Value>) {
        let used = |name: &str| m.revisions.iter().filter(|r| r.numbering.as_deref() == Some(name)).count();
        ScrollArea::vertical().id_salt("numbering-list").max_height(LIST).show(ui, |ui| {
            Grid::new("numbering-rows").num_columns(4).min_col_width(100.0).spacing([16.0, 6.0]).striped(true).show(ui, |ui| {
                for h in [msg!("Name"), msg!("Type"), msg!("Sample"), msg!("Revisions")] {
                    ui.label(RichText::new(t(h)).color(pal().muted));
                }
                ui.end_row();
                for (name, n) in &m.revision_numberings {
                    let on = self.current.as_ref() == Some(name);
                    let row = ui.add(Button::selectable(on, name).right_text("").min_size(vec2(240.0, 0.0)));
                    if row.clicked() {
                        self.current = Some(name.clone());
                    }
                    if row.double_clicked() {
                        self.edit = Some(Edit::new(What::Edit(name.clone()), name.clone(), n.clone()));
                    }
                    ui.label(t(count_name(n.count)));
                    ui.label(sample(n));
                    ui.label(used(name).to_string());
                    ui.end_row();
                }
            });
        });
        ui.add_space(8.0);
        let picked = self.current.as_ref().and_then(|name| m.revision_numberings.get_key_value(name));
        ui.horizontal(|ui| {
            if ui.button(t("New…")).clicked() {
                self.edit = Some(Edit::new(What::New, String::new(), Numbering::default()));
            }
            if ui.add_enabled(picked.is_some(), Button::new(t("Edit…"))).clicked()
                && let Some((name, n)) = picked
            {
                self.edit = Some(Edit::new(What::Edit(name.clone()), name.clone(), n.clone()));
            }
            if ui.add_enabled(picked.is_some(), Button::new(t("Duplicate…"))).clicked()
                && let Some((name, n)) = picked
            {
                let copy = (2..).map(|k| format!("{name} {k}")).find(|c| !m.revision_numberings.contains_key(c));
                self.edit = Some(Edit::new(What::Copy(name.clone()), copy.unwrap_or_default(), n.clone()));
            }
            ui.add_space(24.0);
            let b = ui.add_enabled(picked.is_some_and(|(name, _)| used(name) == 0), Button::new(t("Delete Numbering")));
            if b.clicked()
                && let Some((name, _)) = picked
            {
                run.push(json!({"name": name, "delete": true}));
            }
            if picked.is_some() {
                b.on_disabled_hover_text(t("Revisions are numbered by it: give them another numbering first"));
            }
        });
        if let Some(e) = &self.error {
            ui.label(RichText::new(e.as_str()).color(pal().error));
        }
    }
}

impl BimApp {
    pub(super) fn numbering_dialog(&mut self, ctx: &Context, d: &mut Dialog) {
        let Some(mut q) = d.sequences.take() else { return };
        let model = std::sync::Arc::clone(&self.session.model);
        let mut run = Vec::new();
        let mut close = false;
        let modal = Modal::new(UiId::unique("revision-numberings"), t("Numbering")).icon(Icon::RevisionCloud).width(640.0);
        let r = modal.show(ctx, |ui| {
            crate::popup::body(ui, |ui| q.body(ui, &model, &mut run));
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| close = ui.button(t("Done")).clicked());
            });
        });
        for p in run {
            q.error = self.exec("revision_numbering", &p).err();
        }
        if !(close || r.should_close()) {
            self.edit_numbering(ctx, &mut q);
            d.sequences = Some(q);
        }
    }

    /// The dialog of one sequence, over the list of them.
    fn edit_numbering(&mut self, ctx: &Context, q: &mut Sequences) {
        let Some(mut e) = q.edit.take() else { return };
        let (mut ok, mut cancel) = (false, false);
        let modal = Modal::new(UiId::unique("revision-numbering-edit"), t(e.title())).icon(Icon::RevisionCloud).width(520.0);
        let r = modal.show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ok = e.fields(ui);
                ui.add_space(6.0);
                let shown = e.typed().map(|n| sample(&n)).unwrap_or_default();
                ui.label(RichText::new(tf("Sample: {}", &[&shown])).color(pal().muted));
                if let Some(why) = &e.error {
                    ui.label(RichText::new(why.as_str()).color(pal().error));
                }
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    cancel = ui.button(t("Cancel")).clicked();
                    ok |= ui.add_enabled(!e.name.trim().is_empty(), crate::popup::primary(t("OK"))).clicked();
                });
            });
        });
        if ok && !e.name.trim().is_empty() {
            let made = e.params(&self.session.model).and_then(|p| self.exec("revision_numbering", &p));
            match made {
                Ok(v) => {
                    q.current = v["name"].as_str().map(String::from);
                    q.error = None;
                    return;
                }
                Err(why) => e.error = Some(why),
            }
        }
        if !(cancel || r.should_close()) {
            q.edit = Some(e);
        }
    }
}
