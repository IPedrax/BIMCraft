//! The solver's commands (`routing::solve`): `fittings` reconciles a scope, `fitting` changes one fitting's part or type,
//! `cap_open_ends` caps what is open.

use std::collections::BTreeSet;

use super::{R, Session, Value, absent, bad, category, element_id, flag, ids_param, json, level_param, only, string};
use crate::model::Element;
use crate::routing::solve::{self, Scope};

/// The scope a command's `carrier`, `level`, `system` and `ids` say.
fn scope(c: &str, s: &Session, p: &Value) -> Result<Scope, String> {
    let m = &s.model;
    let carrier = match string(c, p, "carrier")? {
        None => None,
        Some(name) => Some(crate::routing::Carrier::of(&category(&name)).ok_or_else(|| {
            let all: Vec<&str> = crate::routing::Carrier::ALL.iter().map(|k| k.category()).collect();
            bad(c, format!("`carrier` is one of {}, not {name}", all.join(", ")))
        })?),
    };
    let level = if absent(p.get("level")) { None } else { Some(level_param(c, m, p, "level")?) };
    let system = string(c, p, "system")?;
    let ids = if absent(p.get("ids")) { None } else { Some(ids_param(c, m, p)?.into_iter().collect::<BTreeSet<_>>()) };
    Ok(Scope { carrier, level, system, ids })
}

pub(super) fn fittings(s: &mut Session, p: &Value) -> R {
    const C: &str = "fittings";
    if !p.is_object() {
        return Err(bad(C, "params must be an object"));
    }
    only(C, p, &["carrier", "level", "system", "ids", "prune", "reapply", "imported"])?;
    let scope = scope(C, s, p)?;
    let (prune, imported) = (flag(C, p, "prune")?, flag(C, p, "imported")?);
    // Every joint is solved by the current preferences, so `reapply` is what it always does; it is taken for Revit's sake.
    flag(C, p, "reapply")?;
    let (report, stale) = solve::reconcile_scope(s.model_mut(), &scope, prune, imported);
    Ok(json!({
        "placed": report.placed, "updated": report.updated, "removed": report.removed, "split": report.split,
        "stale": stale, "warnings": report.warnings
    }))
}

pub(super) fn fitting(s: &mut Session, p: &Value) -> R {
    const C: &str = "fitting";
    if !p.is_object() {
        return Err(bad(C, "params must be an object"));
    }
    only(C, p, &["id", "upgrade", "downgrade", "type"])?;
    let id = element_id(C, &s.model, &p["id"])?;
    let Some(Element::Component(c)) = s.model.elements.get(id) else {
        return Err(bad(C, format!("{id} is no fitting: give a fitting's id")));
    };
    if c.fitting.is_none() {
        return Err(bad(C, format!("component {id} is no fitting the solver knows: it joins no runs")));
    }
    let (up, down) = (flag(C, p, "upgrade")?, flag(C, p, "downgrade")?);
    let t = string(C, p, "type")?;
    if usize::from(up) + usize::from(down) + usize::from(t.is_some()) != 1 {
        return Err(bad(C, "give one of `upgrade: true`, `downgrade: true` or `type`"));
    }
    if let Some(t) = t {
        let family = c.family.clone();
        let f = s.model.families.get(&family).ok_or_else(|| bad(C, format!("family `{family}` doesn't exist")))?;
        if !f.types.contains_key(&t) {
            let names: Vec<&str> = f.types.keys().map(String::as_str).collect();
            return Err(bad(C, format!("family `{family}` has no type `{t}`: it has {}", names.join(", "))));
        }
        let m = s.model_mut();
        if let Some(Element::Component(c)) = m.elements.get_mut(id) {
            c.type_name = t.clone();
            if let Some(f) = c.fitting.as_mut() {
                f.kept_type = true;
            }
        }
        return Ok(json!({"id": id, "type": t, "kept_type": true}));
    }
    let part = solve::change_part(s.model_mut(), id, up).map_err(|e| bad(C, e))?;
    Ok(json!({"id": id, "part": part}))
}

pub(super) fn cap_open_ends(s: &mut Session, p: &Value) -> R {
    const C: &str = "cap_open_ends";
    if !p.is_object() {
        return Err(bad(C, "params must be an object"));
    }
    only(C, p, &["carrier", "ids"])?;
    let scope = scope(C, s, p)?;
    let report = solve::cap_open_ends(s.model_mut(), &scope);
    Ok(json!({"placed": report.placed, "warnings": report.warnings}))
}
