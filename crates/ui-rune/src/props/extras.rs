//! The palette's rows that come from the project's own data, not from a table of fields: a component's family parameters (by Revit's headings)
//! and the project's parameters of the category (`Manage > Project Parameters`). An edit is a `modify` with `params` (`kind::nested`), as egui's.
//! The keys of rows are `&'static str`, so each parameter's key is made once and kept (`interned`), which caps how many a session keeps.

use std::collections::BTreeSet;
use std::sync::{Mutex, OnceLock};

use bimcraft_core::family::{Kind as Holds, Under};
use bimcraft_core::model::{Element, Id, Model, ParameterKind, Scope};
use bimcraft_core::phasing;
use bimcraft_core::units::Units;
use serde_json::{Value, json};

use super::kind::{self, Kind};
use super::panel::{Editor, Group, Pick, Row};
use crate::lang::t;

/// The most rows the extras give a selection, and the most distinct parameter names a session keeps a key for.
const MOST_ROWS: usize = 200;
const MOST_KEYS: usize = 4096;
/// The longest key kept, and the most materials a list offers.
const MOST_LEN: usize = 200;
const MOST_MATERIALS: usize = 200;

/// `key` as a `&'static str`. shortcut: each distinct key is leaked once, up to `MOST_KEYS`; past that a parameter has no row. Upgrade when rows
/// can hold an owned key.
fn interned(key: String) -> Option<&'static str> {
    static KEYS: OnceLock<Mutex<BTreeSet<&'static str>>> = OnceLock::new();
    let mut keys = KEYS.get_or_init(|| Mutex::new(BTreeSet::new())).lock().ok()?;
    if let Some(known) = keys.get(key.as_str()) {
        return Some(*known);
    }
    if keys.len() >= MOST_KEYS || key.len() > MOST_LEN {
        return None;
    }
    let kept: &'static str = Box::leak(key.into_boxed_str());
    keys.insert(kept);
    Some(kept)
}

/// What every one of `values` holds, or none when they differ (a blank across a selection may be values that differ).
fn shared(values: Vec<Value>) -> Value {
    match values.first() {
        Some(first) if values.iter().all(|v| v == first) => first.clone(),
        _ => Value::Null,
    }
}

fn text_row(key: &'static str, label: &str, kind: Kind, editor: Editor, val: &Value, units: Units) -> Row {
    Row { key, label: label.to_string(), kind, shown: kind::shown(kind, val, units), editor, via: None }
}

/// The project's parameters that mean something for the one category the selection is of, each a row: a field, a check box for a yes or no, or
/// the value read for one a command alone changes. An area is shown, not typed here. None when there is none.
pub fn project_group(m: &Model, ids: &[Id]) -> Option<Group> {
    let cats: BTreeSet<&str> = ids.iter().filter_map(|id| m.elements.get(*id)).map(Element::category).collect();
    let cat = match (cats.len(), cats.first()) {
        (1, Some(c)) => *c,
        _ => return None,
    };
    // One a family has tied to it is the family's, shown with the family's own.
    let family_has = |name: &str| {
        ids.iter().any(|i| {
            let family = m.elements.get(*i).and_then(Element::family).and_then(|(f, _)| m.families.get(f));
            family.is_some_and(|f| f.parameters.iter().any(|q| q.name == name))
        })
    };
    let mut rows = Vec::new();
    for (name, p) in &m.parameters {
        if rows.len() >= MOST_ROWS {
            break;
        }
        if p.scope != Scope::Instance || !p.categories.iter().any(|c| c == cat) || family_has(name) {
            continue;
        }
        let held =
            ids.iter().map(|i| m.elements.get(*i).and_then(Element::params).and_then(|q| q.get(name)).cloned().unwrap_or(Value::Null));
        let val = shared(held.collect());
        let Some(key) = interned(format!("params.{name}")) else { continue };
        let (kind, editor) = match p.kind {
            ParameterKind::YesNo => (Kind::Flag, Editor::Check(val.as_bool().unwrap_or(false))),
            ParameterKind::Length => (Kind::Length, Editor::Text { hint: "" }),
            ParameterKind::Number | ParameterKind::Integer | ParameterKind::Volume | ParameterKind::Angle => {
                (Kind::Number, Editor::Text { hint: "" })
            }
            ParameterKind::Text => (Kind::Text, Editor::Text { hint: "" }),
            ParameterKind::Area => (Kind::Number, Editor::Read),
        };
        let editor = if p.read_only { Editor::Read } else { editor };
        rows.push(text_row(key, name, kind, editor, &val, m.units));
    }
    (!rows.is_empty()).then(|| Group { key: "Project Parameters", name: t("Project Parameters").to_string(), rows })
}

/// The instance parameters of the family the selected components (or doors, or windows) are of, by Revit's headings and then the family's
/// own as Other. One family only: another across the selection has none to show. A parameter a formula works out, or that only reports, is
/// shown and not typed.
pub fn family_groups(m: &Model, ids: &[Id], all: &[Value]) -> Vec<Group> {
    let families: BTreeSet<&str> = ids.iter().filter_map(|id| m.elements.get(*id)?.family().map(|(f, _)| f)).collect();
    let (1, Some(name)) = (families.len(), families.first()) else { return Vec::new() };
    if !ids.iter().all(|i| m.elements.get(*i).is_some_and(|e| e.family().is_some())) {
        return Vec::new();
    }
    let Some(family) = m.families.get(*name) else { return Vec::new() };
    let materials: Vec<Pick> =
        m.materials.keys().take(MOST_MATERIALS).map(|n| Pick { label: n.clone(), value: json!(n), also: None }).collect();
    let mut groups: Vec<Group> = Vec::new();
    for p in family.parameters.iter().filter(|p| p.instance).take(MOST_ROWS) {
        let val = shared(all.iter().map(|j| j["values"][p.name.as_str()].clone()).collect());
        let Some(key) = interned(format!("params.{}", p.name)) else { continue };
        let (kind, editor) = match p.kind {
            Holds::Length => (Kind::Length, Editor::Text { hint: "" }),
            Holds::Number | Holds::Angle | Holds::Integer | Holds::Area | Holds::Volume => (Kind::Number, Editor::Text { hint: "" }),
            Holds::Text | Holds::Url => (Kind::Text, Editor::Text { hint: "" }),
            Holds::YesNo => (Kind::Flag, Editor::Check(val.as_f64().is_some_and(|x| x != 0.0))),
            Holds::Material => {
                (Kind::Text, Editor::Choice { current: materials.iter().position(|o| o.value == val), options: materials.clone() })
            }
            Holds::FamilyType => (Kind::Text, Editor::Read),
        };
        let editor = if p.formula.is_some() || p.reporting { Editor::Read } else { editor };
        let heading = match p.group() {
            Under::Group(g) => g.label(),
            Under::Own(_) => "Other",
        };
        let row = text_row(key, &p.name, kind, editor, &val, m.units);
        match groups.iter_mut().find(|g| g.key == heading) {
            Some(g) => g.rows.push(row),
            None => groups.push(Group { key: heading, name: t(heading).to_string(), rows: vec![row] }),
        }
    }
    groups
}

/// A list row of `options` (the value each sets and its words) with the one in force by its words, none when the elements differ.
fn phase_row(key: &'static str, label: &str, options: Vec<Pick>, now: Option<&str>) -> Row {
    let current = now.and_then(|n| options.iter().position(|o| o.label == n));
    let shown = current.and_then(|i| options.get(i)).map(|o| o.label.clone()).unwrap_or_default();
    Row { key, label: t(label).to_string(), kind: Kind::Text, shown, editor: Editor::Choice { current, options }, via: None }
}

/// Phasing, for elements that hold parameters: the phase each was made in and the one it comes down in, and its design option while the project
/// has any. A value the elements do not share is blank. A door with no phase follows its wall, so the first phase is written out when it is picked.
pub fn phasing_group(m: &Model, ids: &[Id]) -> Option<Group> {
    let held: Vec<&Element> = ids.iter().filter_map(|id| m.elements.get(*id)).collect();
    if held.is_empty() || held.iter().any(|e| e.params().is_none()) || m.phases.is_empty() {
        return None;
    }
    // What they all say of `key`: `Some(None)` is that none says, and `None` that they differ.
    let one = |key: &str| -> Option<Option<String>> {
        let of = |e: &&Element| phasing::value(m, e, key).map(String::from);
        let first = held.first().and_then(of);
        held.iter().all(|e| of(e) == first).then_some(first)
    };
    let (none, main) = (t("<None>").to_string(), t("Main Model").to_string());
    let pick = |label: &str, value: Value| Pick { label: label.to_string(), value, also: None };
    let phases: Vec<Pick> = m.phases.iter().map(|p| pick(p, json!(p))).collect();
    let said = |v: Option<Option<String>>, default: &str| v.map(|v| v.unwrap_or_else(|| default.to_string()));
    let first_phase = m.phases.first().map(String::as_str).unwrap_or_default();
    let mut rows = Vec::new();
    let (created, demolished) = (interned(format!("params.{}", phasing::CREATED))?, interned(format!("params.{}", phasing::DEMOLISHED))?);
    rows.push(phase_row(created, "Phase Created", phases.clone(), said(one(phasing::CREATED), first_phase).as_deref()));
    let down: Vec<Pick> = std::iter::once(pick(&none, Value::Null)).chain(phases).collect();
    rows.push(phase_row(demolished, "Phase Demolished", down, said(one(phasing::DEMOLISHED), &none).as_deref()));
    if !m.option_sets.is_empty() {
        let all = m.option_sets.iter().flat_map(|(set, s)| s.options.iter().map(move |o| format!("{set}: {o}")));
        let options: Vec<Pick> = std::iter::once(pick(&main, Value::Null)).chain(all.map(|o| pick(&o, json!(o)))).take(MOST_ROWS).collect();
        rows.push(phase_row(
            interned(format!("params.{}", phasing::OPTION))?,
            "Design Option",
            options,
            said(one(phasing::OPTION), &main).as_deref(),
        ));
    }
    Some(Group { key: "Phasing", name: t("Phasing").to_string(), rows })
}

#[cfg(test)]
#[path = "extras_tests.rs"]
mod tests;
