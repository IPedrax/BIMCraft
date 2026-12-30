//! What a schedule lists of the project, before its rules: the elements of a phase and of chosen design options
//! ([`Schedule::phase`], [`Schedule::phase_filter`], [`Schedule::options`]), as a view of them shows, and what its linked models
//! build beside its own ([`Schedule::linked`]).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde_json::{Value, json};

use super::Table;
use crate::commands::{bad, name_param, optional_flag};
use crate::graphics::{Graphics, omitted_by_phase};
use crate::model::{Element, Id, Model, Schedule};
use crate::phasing;

/// Whether `sc` keeps to a phase, a phase filter or some design options.
pub(super) fn phased(sc: &Schedule) -> bool {
    sc.phase.is_some() || sc.phase_filter.is_some() || !sc.options.is_empty()
}

/// The elements of the phase and the design options `sc` is of.
pub(super) fn of_phase(m: &Model, sc: &Schedule) -> BTreeSet<Id> {
    let as_view =
        Graphics { phase: sc.phase.clone(), phase_filter: sc.phase_filter.clone(), options: sc.options.clone(), ..Graphics::default() };
    // Without a phase or a filter every phase is listed; without options, every option.
    let gone = if sc.phase.is_some() || sc.phase_filter.is_some() { omitted_by_phase(m, &as_view) } else { BTreeSet::new() };
    let shown = |e: &Element| sc.options.is_empty() || phasing::option_shown(m, &as_view, e);
    m.elements.iter().filter(|(id, e)| !gone.contains(id) && shown(e)).map(|(id, _)| *id).collect()
}

/// Whether a phase, design options and linked elements mean something to `sc`: its rows are of what is built.
pub fn takes(sc: &Schedule) -> bool {
    let cat = sc.category();
    sc.graphic.is_none()
        && sc.takeoff.is_none()
        && !matches!(
            cat.as_str(),
            "view"
                | "sheet"
                | "annotation"
                | "level"
                | "propertyline"
                | super::keynotes::KEYNOTE
                | crate::revisions::LIST
                | crate::revisions::CLOUD
        )
}

/// What is wrong with the phase, the filter and the options `sc` keeps to.
pub(super) fn check(m: &Model, sc: &Schedule) -> Result<(), String> {
    if (phased(sc) || sc.linked) && !takes(sc) {
        let cat = sc.category();
        return Err(format!("a schedule of {cat}s has no phase, design option or linked elements: they are of what is built"));
    }
    if let Some(p) = sc.phase.as_ref().filter(|p| !m.phases.contains(p)) {
        return Err(format!("there's no phase `{p}` (there are: {})", m.phases.join(", ")));
    }
    if let Some(f) = sc.phase_filter.as_ref().filter(|f| !m.phase_filters.contains_key(*f)) {
        let there: Vec<&str> = m.phase_filters.keys().map(String::as_str).collect();
        return Err(format!("there's no phase filter `{f}` (there are: {})", there.join(", ")));
    }
    if sc.options.len() > phasing::MAX_OPTION_SETS {
        return Err(format!("it chooses options of {} sets; a project has up to {}", sc.options.len(), phasing::MAX_OPTION_SETS));
    }
    for (set, option) in &sc.options {
        if !phasing::option_exists(m, &format!("{set}: {option}")) {
            return Err(format!("there's no design option `{set}: {option}`"));
        }
    }
    Ok(())
}

/// Schedule `sc`'s table with the rows of what the loaded links build, each with its link's name ([`super::belongs::Source::Link`]).
pub(super) fn linked_table(m: &Model, sc: &Schedule, on: Option<Id>) -> Result<Table, String> {
    let (seen, origins) = crate::link::made(&Arc::new(m.clone()));
    let name = |link: &Id| match m.elements.get(*link) {
        Some(Element::Link(l)) => l.name.clone(),
        _ => String::new(),
    };
    let links: BTreeMap<Id, String> = origins.iter().map(|(id, (link, _))| (*id, name(link))).collect();
    super::table_of(&seen, sc, on, Some(&links), &mut |maker| maker.all())
}

/// The phase, design options, linked elements and schedule within that parameters `p` of `schedule` give `sc`. Whether any.
pub(crate) fn take(c: &str, p: &Value, sc: &mut Schedule) -> Result<bool, String> {
    let mut changed = false;
    if p.get("phase").is_some() {
        (sc.phase, changed) = (name_param(c, p, "phase")?, true);
    }
    if p.get("phase_filter").is_some() {
        (sc.phase_filter, changed) = (name_param(c, p, "phase_filter")?, true);
    }
    match p.get("options") {
        None => {}
        Some(Value::Null) => (sc.options, changed) = (BTreeMap::new(), true),
        Some(Value::Object(o)) => {
            for (set, option) in o {
                match option {
                    Value::Null => {
                        sc.options.remove(set);
                    }
                    Value::String(name) => {
                        sc.options.insert(set.clone(), name.clone());
                    }
                    v => return Err(bad(c, format!("`options` is {{set: option}}, not {v}"))),
                }
            }
            changed = true;
        }
        Some(v) => return Err(bad(c, format!("`options` is {{set: option}}, not {v}"))),
    }
    if let Some(on) = optional_flag(c, p, "linked")? {
        (sc.linked, changed) = (on, true);
    }
    match p.get("embed") {
        None => {}
        Some(Value::Null) => (sc.embed, changed) = (None, true),
        Some(v) => {
            let mut v = v.clone();
            // A field or a sort field by its name alone, as the schedule's own.
            for (key, by) in [("fields", "name"), ("sort", "field")] {
                for x in v.get_mut(key).and_then(Value::as_array_mut).into_iter().flatten().filter(|x| x.is_string()) {
                    *x = json!({by: x.clone()});
                }
            }
            let mut embed: super::embed::Embed = serde_json::from_value(v).map_err(|e| bad(c, format!("`embed`: {e}")))?;
            embed.of = crate::commands::category(&embed.of);
            (sc.embed, changed) = (Some(embed), true);
        }
    }
    Ok(changed)
}
