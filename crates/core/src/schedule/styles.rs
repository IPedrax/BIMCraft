//! `schedule_style`: the project's named schedule styles renamed, deleted, brought from another project, followed by schedules, and
//! one of them taken by new schedules. `schedule {save_style}` makes them.

use std::path::Path;

use serde_json::{Value, json};

use super::{ScheduleStyle, apply_style};
use crate::commands::{bad, element_id, name_param, only, read_project, string};
use crate::engine::Session;
use crate::library::Kind;
use crate::model::{Element, Model, Schedule};

type R = Result<Value, String>;

fn schedules(m: &mut Model) -> impl Iterator<Item = &mut Schedule> {
    m.elements.values_mut().filter_map(|e| if let Element::Schedule(sc) = e { Some(sc) } else { None })
}

/// The schedules that follow style `name`, dressed as it is now.
pub(crate) fn dress(m: &mut Model, name: &str) {
    let Some(style) = m.schedule_styles.get(name).cloned() else { return };
    let ids: Vec<_> = m
        .elements
        .iter()
        .filter(|(_, e)| matches!(e, Element::Schedule(s) if s.style.as_deref() == Some(name)))
        .map(|(id, _)| *id)
        .collect();
    for id in ids {
        if let Some(Element::Schedule(sc)) = m.elements.get_mut(id) {
            apply_style(sc, &style);
        }
    }
}

/// The styles, who follows each, and which new schedules take.
fn said(m: &Model) -> Value {
    let of = |name: &str| -> Vec<Value> {
        let follows = |e: &Element| matches!(e, Element::Schedule(s) if s.style.as_deref() == Some(name));
        m.elements.iter().filter(|(_, e)| follows(e)).map(|(id, _)| json!(id)).collect()
    };
    let styles: Vec<Value> = m.schedule_styles.keys().map(|n| json!({"name": n, "schedules": of(n)})).collect();
    json!({"styles": styles, "default": m.schedule_style})
}

pub(crate) fn schedule_style(s: &mut Session, p: &Value) -> R {
    let c = "schedule_style";
    only(c, p, &["name", "rename", "delete", "default", "path", "names", "follow", "unfollow"])?;
    // Brought from another project's file, over those of the same name.
    if let Some(path) = string(c, p, "path")? {
        let from = read_project(Path::new(&path), None).map_err(|e| bad(c, e))?;
        let names: Vec<String> = match p.get("names") {
            None | Some(Value::Null) => from.schedule_styles.keys().cloned().collect(),
            Some(Value::Array(a)) => a.iter().filter_map(|v| v.as_str().map(|x| x.trim().to_string())).collect(),
            Some(v) => return Err(bad(c, format!("`names` is a list of styles' names, not {v}"))),
        };
        if names.is_empty() {
            return Err(bad(c, format!("{path} has no schedule styles")));
        }
        let mut brought = Vec::new();
        for n in names {
            let Some(style) = from.schedule_styles.get(&n) else {
                let there: Vec<&str> = from.schedule_styles.keys().map(String::as_str).collect();
                return Err(bad(c, format!("{path} has no schedule style `{n}` (it has: {})", there.join(", "))));
            };
            bring(s.model_mut(), &from, &n, style);
            dress(s.model_mut(), &n);
            brought.push(n);
        }
        return Ok(json!({"brought": brought}));
    }
    if matches!(p.get("default"), Some(Value::Null)) {
        s.model_mut().schedule_style = None;
        return Ok(said(&s.model));
    }
    let Some(name) = name_param(c, p, "name")? else { return Ok(said(&s.model)) };
    if !s.model.schedule_styles.contains_key(&name) {
        let there: Vec<&str> = s.model.schedule_styles.keys().map(String::as_str).collect();
        return Err(bad(
            c,
            format!("there's no schedule style `{name}` (there are: {}); `schedule` with `save_style` makes one", there.join(", ")),
        ));
    }
    if p.get("delete").and_then(Value::as_bool) == Some(true) {
        let m = s.model_mut();
        m.schedule_styles.remove(&name);
        if m.schedule_style.as_ref() == Some(&name) {
            m.schedule_style = None;
        }
        // The schedules that followed it stay as they look.
        schedules(m).filter(|x| x.style.as_ref() == Some(&name)).for_each(|x| x.style = None);
        return Ok(json!({"deleted": name}));
    }
    let mut now = name.clone();
    if let Some(to) = name_param(c, p, "rename")?.filter(|to| *to != name) {
        if s.model.schedule_styles.contains_key(&to) {
            return Err(bad(c, format!("there's a schedule style `{to}` already")));
        }
        let m = s.model_mut();
        if let Some(style) = m.schedule_styles.remove(&name) {
            m.schedule_styles.insert(to.clone(), style);
        }
        if m.schedule_style.as_ref() == Some(&name) {
            m.schedule_style = Some(to.clone());
        }
        schedules(m).filter(|x| x.style.as_ref() == Some(&name)).for_each(|x| x.style = Some(to.clone()));
        now = to;
    }
    match p.get("default") {
        None => {}
        Some(Value::Bool(on)) => s.model_mut().schedule_style = on.then(|| now.clone()),
        Some(v) => return Err(bad(c, format!("`default` is true, false or null, not {v}"))),
    }
    for (key, on) in [("follow", true), ("unfollow", false)] {
        let Some(list) = p.get(key).filter(|v| !v.is_null()) else { continue };
        let list = list.as_array().ok_or_else(|| bad(c, format!("`{key}` is a list of schedules' ids")))?;
        for v in list {
            let id = element_id(c, &s.model, v)?;
            let Some(Element::Schedule(sc)) = s.model_mut().elements.get_mut(id) else {
                return Err(bad(c, format!("{id} is no schedule")));
            };
            sc.style = on.then(|| now.clone());
        }
    }
    dress(s.model_mut(), &now);
    Ok(said(&s.model))
}

/// Style `name` of `from` put in `m`, with the text types and line styles it names that `m` hasn't.
fn bring(m: &mut Model, from: &Model, name: &str, style: &ScheduleStyle) {
    crate::library::schedule_style_refs(&mut style.clone(), &mut |k, n| match k {
        Kind::TextType => {
            if let Some(t) = from.text_types.get(n) {
                m.text_types.entry(n.clone()).or_insert_with(|| t.clone());
            }
        }
        Kind::LineStyle => {
            let Some(l) = from.line_styles.get(n) else { return };
            if let Some((p, pattern)) = l.pattern.as_ref().and_then(|p| Some((p, from.line_patterns.get(p)?))) {
                m.line_patterns.entry(p.clone()).or_insert_with(|| pattern.clone());
            }
            m.line_styles.entry(n.clone()).or_insert_with(|| l.clone());
        }
        _ => {}
    });
    m.schedule_styles.insert(name.to_string(), style.clone());
}
