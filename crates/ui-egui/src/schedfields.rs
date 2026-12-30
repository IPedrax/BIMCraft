//! Schedule Properties' fields, and what its filters and its sort fields have beyond a value and a direction: which source the list of available ones is of (the category, or the room, the wall, the level or the
//! project its elements belong to), what a column is reckoned to, its own unit, and what it says for zero and for no value.

use bimcraft_core::model::{Id, Schedule};
use bimcraft_core::schedule::belongs::{self, Source};
use bimcraft_core::schedule::{self, Field, FieldFormat, Kind};
use bimcraft_core::schedule::{Filter, Op, Sort};
use bimcraft_i18n::msg;
use egui::{ComboBox, Role, Ui, WidgetInfo, vec2};
use serde_json::{Value, json};

use crate::BimApp;
use crate::lang::{t, tf};
use crate::properties::blank;

/// A field as the window names it: the source and that source's field, each in its language.
pub(crate) fn named(name: &str) -> String {
    belongs::said(name, |w| t(w).to_string())
}

/// Which source's fields are listed: none, the category's own.
pub(crate) fn from(ui: &mut Ui, cat: &str, source: &mut Option<Source>) {
    let there = belongs::of(cat);
    if source.is_some_and(|s| !there.contains(&s)) {
        *source = None;
    }
    let l = ui.label(t(msg!("Fields from:")));
    let own = t(msg!("This category"));
    let c = ComboBox::from_id_salt("schedule-source").selected_text(source.map_or(own, |s| t(s.label()))).width(210.0).show_ui(ui, |ui| {
        ui.selectable_value(source, None, own);
        for s in there {
            ui.selectable_value(source, Some(*s), t(s.label()));
        }
    });
    c.response.labelled_by(l.id);
}

/// What a column may be reckoned to over a group and under the rows: total, middle, least, greatest.
const RECKONED: [([bool; 4], &str); 6] = [
    ([false, false, false, false], "No calculation"),
    ([true, false, false, false], "Calculate totals"),
    ([false, true, false, false], "Calculate middle"),
    ([false, false, true, false], msg!("Calculate minimum")),
    ([false, false, false, true], msg!("Calculate maximum")),
    ([false, false, true, true], msg!("Calculate minimum and maximum")),
];

/// What field `f`'s column is reckoned to; whether it was changed.
pub(crate) fn calculation(ui: &mut Ui, i: usize, f: &mut Field, label: egui::Id) -> bool {
    let now = [f.total, f.middle, f.least, f.greatest];
    let mut picked = now;
    let said = RECKONED.iter().find(|(r, _)| *r == now).map_or("", |(_, n)| n);
    let c = ComboBox::from_id_salt(("schedule-calculation", i)).selected_text(t(said)).width(160.0).show_ui(ui, |ui| {
        for (r, name) in RECKONED {
            ui.selectable_value(&mut picked, r, t(name));
        }
    });
    c.response.labelled_by(label);
    [f.total, f.middle, f.least, f.greatest] = picked;
    picked != now
}

/// The rows of field `f`, which holds `kind`: its unit, and what stands for zero and for no value; whether any was changed.
pub(crate) fn shown_as(ui: &mut Ui, i: usize, f: &mut Field, kind: Kind) -> bool {
    let was = f.clone();
    let units = schedule::units_of(kind);
    if !units.is_empty() {
        let l = ui.label(t(msg!("Unit")));
        let mut unit = f.format.as_ref().and_then(|x| x.unit.clone());
        let project = t(msg!("As the project"));
        let c = ComboBox::from_id_salt(("schedule-unit", i))
            .selected_text(unit.clone().unwrap_or_else(|| project.to_string()))
            .width(160.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut unit, None, project);
                for u in units {
                    ui.selectable_value(&mut unit, Some(u.to_string()), u);
                }
            });
        c.response.labelled_by(l.id);
        ui.end_row();
        let format = FieldFormat { unit, ..f.format.clone().unwrap_or_default() };
        f.format = Some(format).filter(|x| !x.is_empty());
    }
    let mut stands = |label: &'static str, plain: &'static str, value: &mut Option<String>| {
        let l = ui.label(t(label));
        let said = |v: &Option<String>| match v.as_deref() {
            None => t(plain).to_string(),
            Some("") => t(msg!("Nothing")).to_string(),
            Some(s) => s.to_string(),
        };
        let c = ComboBox::from_id_salt((label, i)).selected_text(said(value)).width(160.0).show_ui(ui, |ui| {
            for v in [None, Some(String::new()), Some("–".to_string()), Some("-".to_string())] {
                // With no value a cell is empty as it is.
                if v.as_deref() == Some("") && plain == "Nothing" {
                    continue;
                }
                let text = said(&v);
                ui.selectable_value(value, v, text);
            }
        });
        c.response.labelled_by(l.id);
        ui.end_row();
    };
    if matches!(kind, Kind::Number | Kind::Length | Kind::Area | Kind::Volume) {
        stands(msg!("Show zero as"), "0", &mut f.zero);
    }
    stands(msg!("Show no value as"), "Nothing", &mut f.empty);
    *f != was
}

/// Whether calculated field `f` is worked out from the row as shown; whether that was changed.
pub(crate) fn of_row(ui: &mut Ui, f: &mut Field) -> bool {
    let l = ui.label(t(msg!("From the row as shown"))).on_hover_text(t(msg!(
        "Worked out from this schedule's other columns as the row shows them, a group's sums among them. total(Area) is what a column adds up to, subtotal(Area) what it does over the row's first group."
    )));
    let was = f.of_row;
    let r = ui.checkbox(&mut f.of_row, "");
    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, was, t(msg!("From the row as shown"))));
    r.labelled_by(l.id);
    ui.end_row();
    f.of_row != was
}

/// Gives filter `f`, on a field of `kind`, a value its comparison takes, the one it has where it fits.
pub(crate) fn fit(f: &mut Filter, kind: Kind) {
    if !f.op.compares() {
        f.to = None;
    }
    if f.to.is_some() {
        return;
    }
    let one = match &f.value {
        Value::Array(list) => list.first().cloned().unwrap_or(Value::Null),
        v => v.clone(),
    };
    let fits = match kind {
        Kind::Text | Kind::Image => one.is_string(),
        Kind::YesNo => one.is_boolean(),
        _ => one.is_number(),
    };
    let one = if fits { one } else { blank(kind) };
    f.value = match (f.op, &f.value) {
        // Kept, so that has a value and back gives what was there.
        (Op::HasValue | Op::HasNoValue, Value::Array(_)) => Value::Null,
        (Op::HasValue | Op::HasNoValue, v) => v.clone(),
        (Op::Between | Op::NotBetween, Value::Array(list)) if list.len() == 2 => return,
        (Op::Between | Op::NotBetween, _) => json!([one, one]),
        (Op::OneOf | Op::NotOneOf, Value::Array(_)) => return,
        (Op::OneOf | Op::NotOneOf, _) => json!([one]),
        _ => one,
    };
}

/// The fields a filter on `f.field`, of `kind`, may be compared with.
fn others<'a>(f: &Filter, kind: Kind, names: &'a [String], kind_of: &dyn Fn(&str) -> Kind) -> Vec<&'a String> {
    names.iter().filter(|n| **n != f.field && n.as_str() != schedule::ROW_NUMBER && kind_of(n) == kind).collect()
}

/// The field filter `f` is compared with; whether another was picked.
pub(crate) fn compared_with(ui: &mut Ui, i: usize, f: &mut Filter, kind: Kind, names: &[String], kind_of: &dyn Fn(&str) -> Kind) -> bool {
    let now = f.to.clone().unwrap_or_default();
    let c = ComboBox::from_id_salt(("filter-to", i)).selected_text(named(&now)).width(170.0).show_ui(ui, |ui| {
        for n in others(f, kind, names, kind_of) {
            if ui.selectable_label(*n == now, named(n)).clicked() {
                f.to = Some(n.clone());
            }
        }
    });
    c.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, t(msg!("Compared with field"))));
    f.to.as_ref() != Some(&now)
}

/// Whether filter `f` is compared with a field, and minds capitals; whether either changed.
pub(crate) fn filter_more(ui: &mut Ui, f: &mut Filter, names: &[String], kind_of: &dyn Fn(&str) -> Kind) -> bool {
    let kind = kind_of(&f.field);
    let mut edited = false;
    if f.op.compares() {
        let there = others(f, kind, names, kind_of);
        let mut with = f.to.is_some();
        let tip = t(msg!("Compare with another field in place of a value"));
        if ui.add_enabled(!there.is_empty(), egui::Checkbox::new(&mut with, t(msg!("Field")))).on_hover_text(tip).changed() {
            f.to = there.first().filter(|_| with).map(|n| n.to_string());
            f.value = if with { Value::Null } else { blank(kind) };
            edited = true;
        }
    }
    if kind == Kind::Text && !matches!(f.op, Op::HasValue | Op::HasNoValue) {
        edited |= ui.checkbox(&mut f.match_case, t(msg!("Match case"))).on_hover_text(t(msg!("Capitals count: A is not a"))).changed();
    }
    edited
}

impl BimApp {
    /// What sort field `s`, the `i`th, has beyond its header and its footer; whether any of it changed.
    pub(crate) fn sort_more(&mut self, ui: &mut Ui, key: Id, i: usize, s: &mut Sort) -> bool {
        let mut edited = false;
        edited |= ui.checkbox(&mut s.blank, t(msg!("Blank line"))).on_hover_text(t(msg!("An empty line after each group."))).changed();
        ui.add_enabled_ui(s.footer, |ui| {
            let mut title = !s.untitled;
            let tip = t(msg!("What the footer is of, before its count and its totals."));
            if ui.checkbox(&mut title, t(msg!("Footer title"))).on_hover_text(tip).changed() {
                s.untitled = !title;
                edited = true;
            }
        });
        s.untitled &= s.footer;
        ui.add_space(8.0);
        let l = ui
            .label(t(msg!("List these first:")))
            .on_hover_text(t(msg!("Values that come first, in this order, whichever way the field runs.")));
        let hint = t(msg!("Values, with ; between them"));
        let size = vec2(300.0, ui.spacing().interact_size.y);
        if let Some(typed) = ui.allocate_ui(size, |ui| self.field(ui, key, &format!("order.{i}"), s.order.join("; "), l.id, hint)).inner {
            s.order = typed.split(';').map(str::trim).filter(|v| !v.is_empty()).map(str::to_string).collect();
            edited = true;
        }
        edited
    }

    /// Whether schedule `sc` lists chosen elements alone, and the buttons that choose them: the change made, if any.
    pub(crate) fn listed_alone(&mut self, ui: &mut Ui, sc: &Schedule) -> Option<Value> {
        let mut change = None;
        ui.label(egui::RichText::new(t(msg!("Elements"))).strong());
        ui.horizontal(|ui| {
            ui.label(match sc.only.len() {
                0 => t(msg!("Every element of the category")).to_string(),
                n => tf("Only {} chosen elements", &[&n.to_string()]),
            });
            let picked = !self.selection.is_empty();
            if ui.add_enabled(picked, egui::Button::new(t(msg!("Use Selection")))).clicked() {
                change = Some(json!({"only": self.selection}));
            }
            if ui.add_enabled(!sc.only.is_empty(), egui::Button::new(t(msg!("Every Element")))).clicked() {
                change = Some(json!({"only": null}));
            }
        });
        change
    }
}
