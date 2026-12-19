//! The `change_level` command.

use serde_json::{Value, json};

use crate::commands::{bad, ids_param, level_param, only};
use crate::engine::Session;
use crate::ids::Id;
use crate::relevel::*;

pub(crate) fn change_level(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "change_level";
    only(c, p, &["ids", "id", "level"])?;
    let m = &s.model;
    let ids = ids_param(c, m, p)?;
    if p.get("level").is_none_or(Value::is_null) {
        return Err(bad(c, "`level` is the level they go on, by name or id"));
    }
    let to = level_param(c, m, p, "level")?;
    let to_z = m.elevation(to);
    let mut changed = Vec::new();
    for &id in &ids {
        let e = m.elements.get(id).ok_or_else(|| bad(c, format!("no element {id}")))?;
        if let Some(why) = why_not(m, id, e) {
            return Err(bad(c, why));
        }
        if m.is_pinned(id) {
            return Err(bad(c, format!("{} {id} is pinned: `unpin` it first to change its level", e.category())));
        }
        let Some(from) = m.level_of(e) else { continue };
        if from == to {
            continue;
        }
        let by = m.elevation(from) - to_z;
        changed.push((id, moved(e, to, by)));
    }
    let ids: Vec<Id> = changed.iter().map(|(id, _)| *id).collect();
    let model = s.model_mut();
    for (id, e) in changed {
        if let Some(slot) = model.elements.get_mut(id) {
            *slot = e;
        }
    }
    Ok(json!({"changed": ids}))
}
