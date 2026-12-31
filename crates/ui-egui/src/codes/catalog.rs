//! The Building Codes window's catalogues: routing's segments and systems (`codes::is_catalog`), entries by name that a
//! project adds, copies, renames and deletes, besides changing them. An entry deleted that a code holds is null in the
//! tab's rules, so `building_code` keeps it away; one only the project had is simply gone.

use bimcraft_core::codes::Resolved;
use bimcraft_core::routing::Carrier;
use egui::{ComboBox, Grid, RichText, Ui};
use serde_json::{Map, Value, json};

use super::tree::{colour_field, colour_of, human};
use super::{OUTSIDE, changed, from_said};
use crate::lang::{t, tf};
use crate::style::pal;

/// The carrier whose segments (false) or systems (true) section `key` is.
pub(crate) fn carrier_of(key: &str) -> Option<(Carrier, bool)> {
    Carrier::ALL.into_iter().find_map(|c| {
        if c.segments_key() == key {
            Some((c, false))
        } else if c.systems_key() == key {
            Some((c, true))
        } else {
            None
        }
    })
}

/// The entries shown: those not deleted.
pub(crate) fn names(rules: &Map<String, Value>) -> Vec<String> {
    rules.iter().filter(|(_, v)| !v.is_null()).map(|(k, _)| k.clone()).collect()
}

/// Whether `name` can be given to a new entry: not empty, and no entry shown has it.
fn free(rules: &Map<String, Value>, name: &str) -> bool {
    let name = name.trim();
    !name.is_empty() && name.chars().count() <= 128 && rules.get(name).is_none_or(Value::is_null)
}

/// The first of "`name` 2", "`name` 3"… that no entry has.
pub(crate) fn free_name(rules: &Map<String, Value>, name: &str) -> String {
    (2..1000).map(|n| format!("{name} {n}")).find(|n| free(rules, n)).unwrap_or_else(|| format!("{name} copy"))
}

/// A new entry of section `key`: a system classified as its carrier's first kind, or a segment in the shape of `like`
/// (round with one empty size, or rectangular with no widths or depths yet), its material to be named.
pub(crate) fn blank(key: &str, like: Option<&Value>) -> Value {
    let Some((carrier, systems)) = carrier_of(key) else { return json!({}) };
    if systems {
        let kind = carrier.classifications().first().copied().unwrap_or("other");
        return json!({"classification": kind, "abbreviation": "", "colour": [128, 128, 128]});
    }
    let rect = like.is_some_and(|v| v.get("widths").is_some()) && !matches!(carrier, Carrier::Pipe | Carrier::Conduit);
    if rect {
        json!({"material": "", "widths": [], "depths": []})
    } else {
        json!({"material": "", "sizes": [{"dn": null, "inner": null, "outer": null}]})
    }
}

/// Entry `name` deleted: null where the layers hold it, so it stays away; else gone.
pub(crate) fn delete(rules: &mut Map<String, Value>, layered: &Map<String, Value>, name: &str) {
    if layered.get(name).is_some_and(|v| !v.is_null()) {
        rules.insert(name.to_string(), Value::Null);
    } else {
        rules.remove(name);
    }
}

/// Entry `from` called `to`: the one deleted, the other added with what it held.
pub(crate) fn rename(rules: &mut Map<String, Value>, layered: &Map<String, Value>, from: &str, to: &str) -> bool {
    let to = to.trim();
    let Some(v) = rules.get(from).filter(|v| !v.is_null()).cloned() else { return false };
    if !free(rules, to) {
        return false;
    }
    delete(rules, layered, from);
    rules.insert(to.to_string(), v);
    true
}

/// What a segment holds, in a few words: "9 sizes, 20–110" or "15 widths × 15 depths".
pub(crate) fn summary(v: &Value) -> String {
    let len = |k: &str| v.get(k).and_then(Value::as_array).map_or(0, Vec::len);
    if let Some(sizes) = v.get("sizes").and_then(Value::as_array).filter(|s| !s.is_empty()) {
        let dns: Vec<f64> = sizes.iter().filter_map(|s| s.get("dn").and_then(Value::as_f64)).collect();
        let (lo, hi) = dns.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), d| (lo.min(*d), hi.max(*d)));
        return if sizes.len() == 1 && dns.len() == 1 {
            tf("1 size, {}", &[&lo.to_string()])
        } else if sizes.len() == 1 {
            t("1 size").to_string()
        } else if dns.is_empty() {
            tf("{} sizes", &[&sizes.len().to_string()])
        } else {
            tf("{} sizes, {}–{}", &[&sizes.len().to_string(), &lo.to_string(), &hi.to_string()])
        };
    }
    tf("{} widths × {} depths", &[&len("widths").to_string(), &len("depths").to_string()])
}

/// The buttons over a catalogue: a name, and Add, Duplicate, Rename and Delete; the entry they act on is `selected`. What
/// is picked after (the new entry, the one renamed) is returned.
pub(crate) fn tools(
    ui: &mut Ui,
    key: &str,
    rules: &mut Map<String, Value>,
    layered: &Map<String, Value>,
    name: &mut String,
    selected: Option<&str>,
) -> Option<Option<String>> {
    let selected = selected.filter(|s| rules.get(*s).is_some_and(|v| !v.is_null())).map(str::to_string);
    let mut picked = None;
    let systems = carrier_of(key).is_some_and(|(_, s)| s);
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(name).desired_width(260.0).hint_text(if systems {
            t("New system's name")
        } else {
            t("New segment's name")
        }));
        let ok = free(rules, name);
        let add = if systems { t("Add System") } else { t("Add Segment") };
        if ui.add_enabled(ok, egui::Button::new(add)).on_disabled_hover_text(t("Type a name no entry has")).clicked() {
            let like = selected.as_deref().or_else(|| rules.keys().next().map(String::as_str)).and_then(|s| rules.get(s)).cloned();
            let new = name.trim().to_string();
            rules.insert(new.clone(), blank(key, like.as_ref()));
            name.clear();
            picked = Some(Some(new));
        }
        ui.separator();
        let some = selected.is_some();
        if ui
            .add_enabled(some, egui::Button::new(t("Duplicate")))
            .on_hover_text(t("Copy the selected entry, under the name typed or a new one"))
            .on_disabled_hover_text(t("Select an entry first"))
            .clicked()
            && let Some(from) = &selected
            && let Some(v) = rules.get(from).cloned()
        {
            let new = if free(rules, name) { name.trim().to_string() } else { free_name(rules, from) };
            rules.insert(new.clone(), v);
            name.clear();
            picked = Some(Some(new));
        }
        if ui
            .add_enabled(some && free(rules, name), egui::Button::new(t("Rename")))
            .on_hover_text(t("Give the selected entry the name typed"))
            .on_disabled_hover_text(t("Select an entry and type its new name"))
            .clicked()
            && let Some(from) = &selected
            && rename(rules, layered, from, name)
        {
            picked = Some(Some(name.trim().to_string()));
            name.clear();
        }
        if ui.add_enabled(some, egui::Button::new(t("Delete"))).on_disabled_hover_text(t("Select an entry first")).clicked()
            && let Some(from) = &selected
        {
            delete(rules, layered, from);
            picked = Some(None);
        }
    });
    picked
}

/// The round segments of a segments section's rules, by name: what a rule naming a pipe segment picks from.
pub(crate) fn round(rules: Option<&Map<String, Value>>) -> Vec<String> {
    let Some(rules) = rules else { return Vec::new() };
    rules.iter().filter(|(_, v)| v.get("sizes").is_some_and(Value::is_array)).map(|(k, _)| k.clone()).collect()
}

/// A rule naming an entry, picked from `names`; one named that is not among them is shown as it is, to be changed.
pub(crate) fn pick(ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, v: &mut Value, names: &[String]) {
    let now = v.as_str().unwrap_or("").to_string();
    let missing = !names.contains(&now);
    let text = if missing { RichText::new(&now).color(OUTSIDE) } else { RichText::new(&now) };
    let r = ComboBox::from_id_salt(id).selected_text(text).width(260.0).show_ui(ui, |ui| {
        for n in names {
            if ui.selectable_label(*n == now, n).clicked() {
                *v = json!(n);
            }
        }
    });
    if missing {
        r.response.on_hover_text(t("No pipe segment has this name: pick one"));
    }
}

/// The entries deleted that the codes hold, each with the way back.
pub(crate) fn deleted(ui: &mut Ui, rules: &mut Map<String, Value>, layered: &Map<String, Value>) {
    let gone: Vec<String> =
        rules.iter().filter(|(k, v)| v.is_null() && layered.get(*k).is_some_and(|l| !l.is_null())).map(|(k, _)| k.clone()).collect();
    if gone.is_empty() {
        return;
    }
    ui.add_space(6.0);
    ui.label(RichText::new(t("Deleted in this project")).color(pal().muted).small());
    for k in gone {
        ui.horizontal(|ui| {
            ui.label(RichText::new(&k).strikethrough().color(pal().muted));
            if ui.small_button(t("Restore")).clicked()
                && let Some(v) = layered.get(&k)
            {
                rules.insert(k.clone(), v.clone());
            }
        });
    }
}

/// A carrier's systems as one table: name, classification, abbreviation, colour, and where each comes from. The row picked
/// is `card`'s.
pub(crate) fn systems(
    ui: &mut Ui,
    key: &str,
    carrier: Carrier,
    rules: &mut Map<String, Value>,
    layered: &Resolved,
    target: Option<&str>,
    card: &mut Option<(String, String)>,
) {
    let kinds = carrier.classifications();
    Grid::new(("catalog-systems", key)).striped(true).num_columns(5).spacing([14.0, 6.0]).min_col_width(90.0).show(ui, |ui| {
        for head in ["Name", "Classification", "Abbreviation", "Colour", "From"] {
            ui.label(RichText::new(t(head)).color(pal().muted).small());
        }
        ui.end_row();
        for name in names(rules) {
            let Some(Value::Object(o)) = rules.get_mut(&name) else { continue };
            // Each widget straight in the grid, one cell each (a scope around them would be one cell); ids by name.
            let on = card.as_ref().is_some_and(|(s, r)| s == key && *r == name);
            if ui.selectable_label(on, &name).clicked() {
                *card = Some((key.to_string(), name.clone()));
            }
            let now = o.get("classification").and_then(Value::as_str).unwrap_or("").to_string();
            ComboBox::from_id_salt(("classification", key, &name)).selected_text(human(&now)).width(170.0).show_ui(ui, |ui| {
                for k in kinds {
                    if ui.selectable_label(now == *k, human(k)).clicked() {
                        o.insert("classification".into(), json!(k));
                    }
                }
            });
            let mut abbr = o.get("abbreviation").and_then(Value::as_str).unwrap_or("").to_string();
            if ui
                .add_sized(
                    [90.0, ui.spacing().interact_size.y],
                    egui::TextEdit::singleline(&mut abbr).id_salt(("abbreviation", key, &name)),
                )
                .changed()
            {
                o.insert("abbreviation".into(), json!(abbr));
            }
            let mut colour = o.get("colour").cloned().unwrap_or(json!([128, 128, 128]));
            let rgb = colour_of("colour", &colour).unwrap_or([128, 128, 128]);
            if colour_field(ui, &mut colour, rgb) {
                o.insert("colour".into(), colour);
            }
            // Where it comes from, or that the project changed it, with the way back.
            let now = rules.get(&name).cloned().unwrap_or(Value::Null);
            match layered.value.get(&name) {
                Some(code) if changed(&now, code) => {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(target.unwrap_or(t("project"))).color(OUTSIDE).small());
                        if ui.small_button(t("Reset")).clicked() {
                            rules.insert(name.clone(), code.clone());
                        }
                    });
                }
                Some(_) => {
                    ui.label(RichText::new(from_said(layered.from.get(&name))).color(pal().muted).small());
                }
                None => {
                    ui.label(RichText::new(t("new in this project")).color(OUTSIDE).small());
                }
            }
            ui.end_row();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(v: Value) -> Map<String, Value> {
        v.as_object().cloned().unwrap_or_default()
    }

    #[test]
    fn an_entry_the_codes_hold_is_deleted_as_null_and_one_the_project_added_is_gone() {
        let layered = rules(json!({"Gas": {"classification": "gas"}}));
        let mut now = rules(json!({"Gas": {"classification": "gas"}, "Mine": {"classification": "other"}}));
        delete(&mut now, &layered, "Gas");
        delete(&mut now, &layered, "Mine");
        assert_eq!(now.get("Gas"), Some(&Value::Null));
        assert!(!now.contains_key("Mine"));
        assert!(names(&now).is_empty());
    }

    #[test]
    fn a_rename_moves_what_it_holds_and_refuses_a_name_taken() {
        let layered = rules(json!({"A": {"x": 1}}));
        let mut now = rules(json!({"A": {"x": 1}, "B": {"x": 2}}));
        assert!(!rename(&mut now, &layered, "A", "B"), "B is taken");
        assert!(!rename(&mut now, &layered, "A", "  "), "a name is not blank");
        assert!(rename(&mut now, &layered, "A", "C"));
        assert_eq!(now.get("A"), Some(&Value::Null), "the codes' A stays away");
        assert_eq!(now.get("C"), Some(&json!({"x": 1})));
    }

    #[test]
    fn a_rule_naming_a_pipe_segment_picks_from_the_round_ones() {
        let now = rules(json!({"PE": {"sizes": [{"dn": 20}]}, "Gone": null, "Duct": {"widths": [100], "depths": [100]}}));
        assert_eq!(round(Some(&now)), ["PE"]);
        assert!(round(None).is_empty());
    }

    #[test]
    fn a_copy_takes_the_first_free_name() {
        let now = rules(json!({"PE": {}, "PE 2": {}}));
        assert_eq!(free_name(&now, "PE"), "PE 3");
    }

    #[test]
    fn a_new_entry_has_its_carriers_shape() {
        assert_eq!(blank("pipe_systems", None)["classification"], json!("cold"));
        assert_eq!(blank("duct_systems", None)["classification"], json!("supply_air"));
        let rect = json!({"widths": [100], "depths": [100]});
        assert!(blank("duct_segments", Some(&rect)).get("widths").is_some());
        assert!(blank("pipe_segments", Some(&rect)).get("sizes").is_some(), "a pipe is round, whatever it is like");
        assert_eq!(summary(&json!({"widths": [1, 2], "depths": [3]})), "2 widths × 1 depths");
        assert_eq!(summary(&json!({"sizes": [{"dn": 20}, {"dn": 110}]})), "2 sizes, 20–110");
        assert_eq!(summary(&json!({"sizes": [{"dn": null}]})), "1 size");
    }
}
