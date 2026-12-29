//! Schedule Properties' fields: which source the list of available ones is of (the category, or the room, the wall, the level or the
//! project its elements belong to), what a column is reckoned to, its own unit, and what it says for zero and for no value.

use bimcraft_core::schedule::belongs::{self, Source};
use bimcraft_core::schedule::{self, Field, FieldFormat, Kind};
use bimcraft_i18n::msg;
use egui::{ComboBox, Role, Ui, WidgetInfo};

use crate::lang::t;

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
    let c = ComboBox::from_id_salt(("schedule-calculation", i)).selected_text(t(said)).width(180.0).show_ui(ui, |ui| {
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
            .width(180.0)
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
        let c = ComboBox::from_id_salt((label, i)).selected_text(said(value)).width(180.0).show_ui(ui, |ui| {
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
