//! The commands of parts: `create_parts` takes elements apart, `part` says what parts are, `parts` lists them
//! ([parts](../../../../docs/areas/parts.md)).

use serde_json::{Value, json};

use super::Source;
use crate::commands::{absent, bad, count_opt, element_id, element_json, element_json_with, flag, ids_param, only, optional_flag, string};
use crate::engine::Session;
use crate::model::{Element, Id, MAX_LAYERS, Model};

type R = Result<Value, String>;

pub(crate) fn create_parts(s: &mut Session, p: &Value) -> R {
    let c = "create_parts";
    only(c, p, &["ids", "id"])?;
    let m = &s.model;
    let hosts = ids_param(c, m, p)?;
    if hosts.is_empty() {
        return Err(bad(c, "`ids` names no element"));
    }
    let (mut existing, mut wanted) = (Vec::new(), Vec::new());
    for &host in &hosts {
        let (has, lacks) = super::missing(m, host).map_err(|e| bad(c, e))?;
        existing.extend(has);
        wanted.extend(lacks);
    }
    if wanted.is_empty() {
        let what = if hosts.len() == 1 { "the element has its parts" } else { "every one of the elements has its parts" };
        return Err(bad(c, format!("{what} already ({existing:?}); `parts` lists them")));
    }
    let m = s.model_mut();
    let ids: Vec<Id> = wanted.into_iter().map(|part| m.insert(Element::Part(part))).collect();
    Ok(json!({"ids": ids, "existing": existing}))
}

/// Refused where one of `ids` is no part, with what to do.
fn all_parts(c: &str, m: &Model, ids: &[Id], instead: &str) -> Result<(), String> {
    match ids.iter().find_map(|id| m.elements.get(*id).filter(|e| !matches!(e, Element::Part(_))).map(|e| (id, e))) {
        Some((id, e)) => Err(bad(c, format!("{} {id} isn't a part; {instead}", e.category()))),
        None => Ok(()),
    }
}

pub(crate) fn part(s: &mut Session, p: &Value) -> R {
    let c = "part";
    only(c, p, &["id", "ids", "material", "excluded", "layer"])?;
    let m = &s.model;
    let ids = ids_param(c, m, p)?;
    all_parts(c, m, &ids, "`parts` lists the parts there are, and `create_parts` makes an element's")?;
    // Null and blank give its layer's back.
    let material = match p.get("material") {
        None => None,
        Some(_) => Some(string(c, p, "material")?.unwrap_or_default().trim().to_string()),
    };
    if let Some(name) = material.as_ref().filter(|n| !n.is_empty() && !m.materials.contains_key(*n)) {
        return Err(bad(c, format!("material `{name}` isn't in the library; add it with `material`, or give null for its layer's")));
    }
    let excluded = optional_flag(c, p, "excluded")?;
    let layer = match p.get("layer") {
        None => None,
        v if absent(v) => Some(None),
        Some(v) => {
            let n = v.as_u64().and_then(|n| usize::try_from(n).ok()).filter(|n| (1..=MAX_LAYERS).contains(n));
            let what = "a layer of its host in the last phase, counted from 1, or null for all of its host";
            Some(Some(n.ok_or_else(|| bad(c, format!("`layer` is {what}, not {v}")))?))
        }
    };
    let mut edited = Vec::new();
    for &id in &ids {
        let Some(Element::Part(old)) = m.elements.get(id) else { continue };
        let mut part = old.clone();
        if let Some(name) = &material {
            part.material = Some(name.clone()).filter(|n| !n.is_empty());
        }
        if let Some(x) = excluded {
            part.excluded = x;
        }
        match layer {
            None => {}
            Some(None) => part.source = Source::Whole,
            Some(Some(n)) => {
                let host = m.elements.get(part.host).and_then(|e| crate::takeoff::layers_of(m, e));
                let Some((kind, name, layers)) = host else {
                    return Err(bad(c, format!("part {id}: what it is a part of has no layers; give `layer` null for all of it")));
                };
                let Some(l) = layers.get(n - 1) else {
                    return Err(bad(c, format!("part {id}: {kind} type `{name}` has {} layers, not a layer {n}", layers.len())));
                };
                if super::unnamed(l.guid) {
                    return Err(bad(
                        c,
                        format!("part {id}: layer {n} of {} has no `guid`; give it one with `{kind}_composition`", m.shown(part.host)),
                    ));
                }
                part.source = Source::Layer(l.guid);
            }
        }
        if part != *old {
            edited.push((id, part));
        }
    }
    if !edited.is_empty() {
        let m = s.model_mut();
        for (id, part) in edited {
            m.elements.insert(id, Element::Part(part));
        }
    }
    match (p.get("ids"), ids.as_slice()) {
        (None, [one]) => Ok(element_json(&s.model, *one)),
        _ => Ok(json!({"modified": ids})),
    }
}

pub(crate) fn parts(s: &mut Session, p: &Value) -> R {
    let c = "parts";
    only(c, p, &["host", "ids", "conflicts", "limit", "offset"])?;
    let m = &s.model;
    let ids: Vec<Id> = match (absent(p.get("ids")), p.get("host").filter(|v| !v.is_null())) {
        (false, Some(_)) => return Err(bad(c, "give `host` or `ids`, not both")),
        (false, None) => {
            let ids = ids_param(c, m, p)?;
            all_parts(c, m, &ids, "give `host` for an element's parts")?;
            ids
        }
        (true, Some(host)) => m.parts_of(element_id(c, m, host)?),
        (true, None) => m.elements.iter().filter(|(_, e)| matches!(e, Element::Part(_))).map(|(id, _)| *id).collect(),
    };
    let only_conflicts = flag(c, p, "conflicts")?;
    let (limit, offset) = (count_opt(c, p, "limit", 500)?, count_opt(c, p, "offset", 0)?);
    // Each is worked out once, to know which are in conflict; those of the page are kept.
    let rooms = crate::rooms::Rooms::new(m);
    let (mut count, mut conflicts, mut page) = (0, 0, Vec::new());
    for id in ids {
        let row = element_json_with(m, id, &rooms);
        let broken = row.get("conflict").is_some();
        conflicts += usize::from(broken);
        if only_conflicts && !broken {
            continue;
        }
        if count >= offset && page.len() < limit {
            page.push(row);
        }
        count += 1;
    }
    Ok(json!({"count": count, "returned": page.len(), "conflicts": conflicts, "parts": page}))
}
