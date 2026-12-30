//! What a schedule lists of the project, under Schedule Properties' filters: its phase, phase filter and design options, the
//! elements of linked models, and the schedule within its rows. The core's `schedule/scope.rs` and `schedule/embed.rs` do it.

use bimcraft_core::model::{Model, Schedule};
use bimcraft_core::schedule::{self, embed};
use bimcraft_i18n::msg;
use egui::{self, ComboBox, Ui};
use serde_json::{Value, json};

use crate::lang::{category, t};

/// A list of `names` with `none` before them, under the caption `label`: what was chosen, when it was.
fn choose(ui: &mut Ui, label: &str, none: &str, names: &[String], now: Option<&str>) -> Option<Option<String>> {
    let mut chosen = None;
    ui.horizontal(|ui| {
        let caption = ui.label(label);
        let r = ComboBox::from_id_salt(("schedule-scope", label)).selected_text(now.unwrap_or(none)).width(220.0).show_ui(ui, |ui| {
            if ui.selectable_label(now.is_none(), none).clicked() && now.is_some() {
                chosen = Some(None);
            }
            for n in names {
                if ui.selectable_label(now == Some(n), n).clicked() && now != Some(n) {
                    chosen = Some(Some(n.clone()));
                }
            }
        });
        r.response.labelled_by(caption.id);
    });
    chosen
}

/// The rows of the Filter tab that say which phase, options and models schedule `sc` lists: the change made, if any.
pub(crate) fn scope(ui: &mut Ui, m: &Model, sc: &Schedule) -> Option<Value> {
    let mut change = None;
    if schedule::scope::takes(sc) {
        if let Some(to) = choose(ui, t(msg!("Phase")), t(msg!("Every phase")), &m.phases, sc.phase.as_deref()) {
            change = Some(json!({"phase": to}));
        }
        let filters: Vec<String> = m.phase_filters.keys().cloned().collect();
        if let Some(to) = choose(ui, t(msg!("Phase Filter")), t(msg!("None")), &filters, sc.phase_filter.as_deref()) {
            change = Some(json!({"phase_filter": to}));
        }
        for (set, options) in &m.option_sets {
            let now = sc.options.get(set).map(String::as_str);
            let none = if sc.options.is_empty() { t(msg!("Every option")) } else { t(msg!("Primary option")) };
            if let Some(to) = choose(ui, set, none, &options.options, now) {
                change = Some(json!({"options": {set.as_str(): to}}));
            }
        }
        let mut on = sc.linked;
        let tip = t(msg!("Rows of what the linked models build too; the field Link: Name says whose each is"));
        if ui.checkbox(&mut on, t(msg!("Include elements in links"))).on_hover_text(tip).changed() {
            change = Some(json!({"linked": on}));
        }
    }
    within(ui, m, sc).or(change)
}

/// The schedule within its rows: what it is of, its fields and what it is sorted by.
fn within(ui: &mut Ui, m: &Model, sc: &Schedule) -> Option<Value> {
    let may = embed::categories(&sc.category());
    if may.is_empty() {
        return None;
    }
    let mut change = None;
    let send = |e: &embed::Embed| serde_json::to_value(e).ok().map(|e| json!({"embed": e}));
    ui.add_space(8.0);
    ui.separator();
    ui.label(egui::RichText::new(t(msg!("Embedded schedule"))).strong());
    let names: Vec<String> = may.iter().map(|c| category(c, true)).collect();
    let now = sc.embed.as_ref().map(|e| category(&e.of, true));
    if let Some(to) = choose(ui, t(msg!("Under each row")), t(msg!("Nothing")), &names, now.as_deref()) {
        let of = to.and_then(|to| names.iter().position(|n| *n == to)).and_then(|i| may.get(i));
        // As many of its usual fields as there are columns for.
        let room = sc.fields.iter().filter(|f| !f.hidden).count().saturating_sub(1).max(1);
        change = Some(json!({"embed": of.map(|of| {
            let fields: Vec<String> = schedule::defaults(of).into_iter().take(room).map(|f| f.name).collect();
            json!({"of": of, "fields": fields})
        })}));
    }
    let Some(embed) = &sc.embed else { return change };
    let there: Vec<String> = schedule::fields(m, &embed.of).into_iter().map(|(n, _)| n).filter(|n| n != schedule::ROW_NUMBER).collect();
    ui.horizontal_wrapped(|ui| {
        for (i, f) in embed.fields.iter().enumerate() {
            if ui.button(format!("{} ×", t(&f.name))).on_hover_text(t(msg!("Take this field out"))).clicked() && embed.fields.len() > 1 {
                let mut e = embed.clone();
                e.fields.remove(i);
                change = send(&e);
            }
        }
        ui.menu_button(t(msg!("Add Field")), |ui| {
            egui::ScrollArea::vertical().max_height(280.0).show(ui, |ui| {
                for n in there.iter().filter(|n| !embed.fields.iter().any(|f| f.name == **n)) {
                    if ui.button(t(n)).clicked() {
                        let mut e = embed.clone();
                        e.fields.push(schedule::Field { name: n.clone(), ..Default::default() });
                        change = send(&e);
                        ui.close();
                    }
                }
            });
        });
    });
    let mut on = !embed.no_headings;
    if ui.checkbox(&mut on, t(msg!("Show its headings"))).changed() {
        change = send(&embed::Embed { no_headings: !on, ..embed.clone() });
    }
    change
}
