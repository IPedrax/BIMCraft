//! `column_schedule`: makes, changes and reads a graphical column schedule ([`crate::column_schedule`]).

use super::*;
use crate::column_schedule::{ColumnSchedule, Kinds, MAX_HIDDEN, MAX_SCHEDULES, PER_ROW, SCALE, layout};

/// What schedule `id` says.
fn json_of(m: &Model, id: Id) -> R {
    let Some(Element::ColumnSchedule(cs)) = m.elements.get(id) else {
        return Err(format!("column_schedule: element {id} is not a graphical column schedule"));
    };
    let l = layout(m, cs);
    let level = |g: &Guid| m.level(*g).map(|l| l.name.clone());
    let columns: Vec<Value> = l
        .stacks
        .iter()
        .map(|s| {
            let pieces: Vec<Value> =
                s.pieces.iter().map(|p| json!({"type": p.type_name, "base": p.base, "top": p.top, "ids": p.ids})).collect();
            json!({"locations": s.locations, "pieces": pieces})
        })
        .collect();
    let levels: Vec<Value> = l.levels.iter().map(|(name, z)| json!({"name": name, "elevation": z})).collect();
    Ok(json!({
        "id": id, "name": cs.name, "scale": cs.scale, "kinds": cs.kinds.name(), "from": cs.from.as_ref().and_then(level),
        "to": cs.to.as_ref().and_then(level), "hidden_levels": cs.hidden_levels.iter().filter_map(level).collect::<Vec<_>>(),
        "group": cs.group, "off_grid": cs.off_grid, "per_row": cs.per_row, "levels": levels, "columns": columns, "left_out": l.left_out,
    }))
}

pub(super) fn column_schedule(s: &mut Session, p: &Value) -> R {
    let c = "column_schedule";
    only(c, p, &["id", "name", "scale", "kinds", "from", "to", "hidden_levels", "group", "off_grid", "per_row"])?;
    let m = &s.model;
    let given = |k: &str| !absent(p.get(k));
    let old = match p.get("id").filter(|v| !v.is_null()) {
        Some(v) => {
            let id = element_id(c, m, v)?;
            match m.elements.get(id) {
                Some(Element::ColumnSchedule(cs)) => Some((id, cs.clone())),
                _ => return Err(bad(c, format!("element {id} is not a graphical column schedule"))),
            }
        }
        None => None,
    };
    if let Some((id, _)) = &old
        && p.as_object().is_none_or(|o| o.len() == 1)
    {
        return json_of(m, *id);
    }
    let name = name_param(c, p, "name")?;
    let mut cs = match &old {
        Some((_, cs)) => cs.clone(),
        None => {
            if m.lookup().rare("columnschedule").count() >= MAX_SCHEDULES {
                return Err(bad(c, format!("a project holds no more than {MAX_SCHEDULES} of them")));
            }
            ColumnSchedule::new(m.free_view_name(m.language.word(msg!("Graphical Column Schedule")), false))
        }
    };
    if let Some(n) = name {
        cs.name = n;
    }
    if let Some(x) = num(c, p, "scale")? {
        if !(x.is_finite() && SCALE.contains(&x)) {
            return Err(bad(c, format!("`scale` is {} to {}, not {x}", SCALE.start(), SCALE.end())));
        }
        cs.scale = x;
    }
    if let Some(k) = string(c, p, "kinds")? {
        cs.kinds =
            Kinds::named(&k).ok_or_else(|| bad(c, format!("`kinds` is one of {}, not `{k}`", Kinds::ALL.map(Kinds::name).join(", "))))?;
    }
    let level = |v: &Value| level_param(c, m, &json!({"level": v}), "level");
    for (key, held) in [("from", &mut cs.from), ("to", &mut cs.to)] {
        match p.get(key) {
            None => {}
            Some(Value::Null) => *held = None,
            Some(v) => *held = Some(level(v)?),
        }
    }
    if let (Some(a), Some(b)) = (cs.from, cs.to)
        && m.elevation(a) >= m.elevation(b)
    {
        return Err(bad(c, "`from` must be a level below `to`"));
    }
    match p.get("hidden_levels") {
        None => {}
        Some(Value::Null) => cs.hidden_levels.clear(),
        Some(Value::Array(a)) if a.len() <= MAX_HIDDEN => {
            cs.hidden_levels = a.iter().map(level).collect::<Result<BTreeSet<Guid>, String>>()?.into_iter().collect();
        }
        Some(_) => return Err(bad(c, format!("`hidden_levels` is a list of up to {MAX_HIDDEN} levels, by name or id"))),
    }
    if given("group") {
        cs.group = flag(c, p, "group")?;
    }
    if given("off_grid") {
        cs.off_grid = flag(c, p, "off_grid")?;
    }
    if let Some(n) = num(c, p, "per_row")? {
        if n.fract() != 0.0 || !(*PER_ROW.start() as f64..=*PER_ROW.end() as f64).contains(&n) {
            return Err(bad(c, format!("`per_row` is a whole number from {} to {}, not {n}", PER_ROW.start(), PER_ROW.end())));
        }
        cs.per_row = n as usize;
    }
    let id = match old {
        Some((id, _)) => {
            s.model_mut().elements.insert(id, Element::ColumnSchedule(cs));
            id
        }
        None => s.model_mut().insert(Element::ColumnSchedule(cs)),
    };
    json_of(&s.model, id)
}
