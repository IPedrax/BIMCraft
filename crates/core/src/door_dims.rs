//! Automatic dimension rules (`AutoDimension`): parsing and validation of the `auto` parameter, and keeping an
//! automatic door-position dimension in step with the command that moved its door, wall or level's walls.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::Value;

use crate::commands::bad;
use crate::engine::Session;
use crate::model::{AutoDimension, DimKind, Dimension, Element, Face, Guid, Id, Line, Model};

/// `auto` of `dimension`: `{"kind": "door_position", "door": id or GUID}` or
/// `{"kind": "building_chain", "level": id or GUID, "key": "wall:<GUID>:layers"}`.
pub(crate) fn parse_auto(c: &str, m: &Model, v: &Value) -> Result<AutoDimension, String> {
    let Some(o) = v.as_object() else {
        return Err(bad(c, "`auto` must be {\"kind\": \"door_position\", …} or {\"kind\": \"building_chain\", …}, or null"));
    };
    let kind = match o.get("kind") {
        Some(Value::String(kind)) => kind.as_str(),
        Some(v) => return Err(bad(c, format!("`auto.kind` must be `door_position` or `building_chain`, got {v}"))),
        None => return Err(bad(c, "`auto.kind` is required: `door_position` or `building_chain`")),
    };
    match kind {
        "door_position" => {
            for key in o.keys() {
                if !matches!(key.as_str(), "kind" | "door") {
                    return Err(bad(c, format!("`auto` has no key `{key}`")));
                }
            }
            let door_value =
                o.get("door").filter(|v| !v.is_null()).ok_or_else(|| bad(c, "`auto.door` is required: a door's id or GUID"))?;
            let Ok(g) = serde_json::from_value::<Guid>(door_value.clone()) else {
                return Err(bad(c, format!("`auto.door` must name a door (an id or GUID), got {door_value}")));
            };
            let Some(door_id) = m.elements.id(g) else {
                return Err(bad(c, format!("`auto.door` is an unknown element: {door_value}")));
            };
            if !matches!(m.elements.get(door_id), Some(Element::Door(_))) {
                let what = m.elements.get(door_id).map_or("nothing", |e| e.category());
                return Err(bad(c, format!("`auto.door` must name a door, and {door_id} is a {what}")));
            }
            Ok(AutoDimension::DoorPosition { door: m.guid(door_id) })
        }
        "building_chain" => {
            for key in o.keys() {
                if !matches!(key.as_str(), "kind" | "level" | "key") {
                    return Err(bad(c, format!("`auto` has no key `{key}`")));
                }
            }
            let level_value =
                o.get("level").filter(|v| !v.is_null()).ok_or_else(|| bad(c, "`auto.level` is required: a level's id or GUID"))?;
            let Ok(g) = serde_json::from_value::<Guid>(level_value.clone()) else {
                return Err(bad(c, format!("`auto.level` must name a level (an id or GUID), got {level_value}")));
            };
            let Some(level_id) = m.elements.id(g) else {
                return Err(bad(c, format!("`auto.level` is an unknown element: {level_value}")));
            };
            if !matches!(m.elements.get(level_id), Some(Element::Level(_))) {
                let what = m.elements.get(level_id).map_or("nothing", |e| e.category());
                return Err(bad(c, format!("`auto.level` must name a level, and {level_id} is a {what}")));
            }
            let key_value = o
                .get("key")
                .filter(|v| !v.is_null())
                .ok_or_else(|| bad(c, "`auto.key` is required: 1 to 128 characters of a-z, 0-9, :, _, . or -"))?;
            let key = key_value.as_str().ok_or_else(|| bad(c, format!("`auto.key` must be text, got {key_value}")))?;
            if key.is_empty()
                || key.chars().count() > 128
                || !key.chars().all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || matches!(ch, ':' | '_' | '.' | '-'))
            {
                return Err(bad(c, "`auto.key` must be 1 to 128 characters of a-z, 0-9, :, _, . or -"));
            }
            Ok(AutoDimension::BuildingChain { level: m.guid(level_id), key: key.to_string() })
        }
        _ => Err(bad(c, format!("`auto.kind` must be `door_position` or `building_chain`, got `{kind}`"))),
    }
}

fn unit(line: Line) -> Option<crate::geom::P2> {
    (line.0.dist(line.1) > crate::model::TOL).then(|| (line.1 - line.0).unit())
}

/// Checks an automatic dimension after its fields were applied (`current`, when editing): an aligned dimension
/// between one jamb of its door and one face of another wall on the door's level, with parallel lines, and at
/// most one such dimension per door.
pub(crate) fn validate_auto(c: &str, m: &Model, current: Option<Id>, d: &Dimension) -> Result<(), String> {
    let Some(auto) = &d.auto else { return Ok(()) };
    if let AutoDimension::BuildingChain { level, key } = auto {
        if d.level != *level {
            return Err(bad(c, "auto.level must be the dimension's level"));
        }
        match d.kind {
            DimKind::Aligned => {}
            DimKind::Linear if d.orient.is_some() => {}
            _ => return Err(bad(c, "a building_chain dimension must be aligned or linear (linear needs `orient`)")),
        }
        if d.refs.len() < 2 {
            return Err(bad(c, "a building_chain dimension needs two references at least"));
        }
        for r in &d.refs {
            let resolved = if r.point.is_some() { m.reference_point(r).map(|_| ()) } else { m.reference_line(r).map(|_| ()) };
            resolved.map_err(|e| bad(c, e))?;
        }
        if let Some((other_id, _)) = m.elements.iter().find(|(id, e)| {
            Some(**id) != current
                && matches!(e, Element::Dimension(o)
                    if matches!(&o.auto, Some(AutoDimension::BuildingChain { level: l, key: k }) if l == level && k == key))
        }) {
            return Err(bad(
                c,
                format!("another automatic building dimension already tracks {key} on level {level} (dimension {other_id})"),
            ));
        }
        return Ok(());
    }
    let AutoDimension::DoorPosition { door } = auto else { return Ok(()) };
    let door = *door;
    let Some(door_id) = m.elements.id(door) else {
        return Err(bad(c, format!("`auto.door` is an unknown element: {door}")));
    };
    let Some(Element::Door(o)) = m.elements.get(door_id) else {
        let what = m.elements.get(door_id).map_or("nothing", |e| e.category());
        return Err(bad(c, format!("`auto.door` must name a door, and {door_id} is a {what}")));
    };
    if d.kind != DimKind::Aligned {
        return Err(bad(c, "`auto` is only for an aligned dimension"));
    }
    if d.refs.len() != 2 {
        return Err(bad(c, "`auto` needs two references: a door jamb and a wall face"));
    }
    let door_guid = m.guid(door_id);
    let Some(jamb_index) = d.refs.iter().position(|r| r.id == door_guid && matches!(r.face, Face::Start | Face::End)) else {
        return Err(bad(c, "`auto` needs one reference to a door jamb (face start or end) and one to a wall face"));
    };
    let jamb_ref = d.refs[jamb_index];
    let wall_ref = d.refs[1 - jamb_index];
    let Some(wall_id) = m.elements.id(wall_ref.id) else {
        return Err(bad(c, "`auto` needs one reference to a wall face (start, end, left or right) and one to a door jamb"));
    };
    if !matches!(wall_ref.face, Face::Start | Face::End | Face::Left | Face::Right) {
        return Err(bad(c, "`auto` wall face must be start, end, left or right"));
    }
    if !matches!(m.elements.get(wall_id), Some(Element::Wall(_))) {
        let what = m.elements.get(wall_id).map_or("nothing", |e| e.category());
        return Err(bad(c, format!("`auto` needs one reference to a wall face, and {wall_id} is a {what}")));
    }
    if wall_ref.id == o.host {
        return Err(bad(c, "`auto` wall face can't be the door's own wall"));
    }
    let Some(host) = m.wall(o.host) else {
        return Err(bad(c, "`auto.door`'s host wall is missing"));
    };
    if d.level != host.level {
        return Err(bad(c, "`auto` must be on the door's level"));
    }
    let (Ok(jamb_line), Ok(wall_line)) = (m.reference_line(&jamb_ref), m.reference_line(&wall_ref)) else {
        return Err(bad(c, "`auto` references don't resolve to lines"));
    };
    let (Some(a), Some(b)) = (unit(jamb_line), unit(wall_line)) else {
        return Err(bad(c, "`auto` references must be lines"));
    };
    if a.cross(b).abs() > 0.01 {
        return Err(bad(c, "`auto` references must be parallel lines"));
    }
    if let Some((other_id, _)) = m.elements.iter().find(|(id, e)| {
        Some(**id) != current
            && matches!(e, Element::Dimension(other) if matches!(&other.auto, Some(AutoDimension::DoorPosition { door: g }) if *g == door))
    }) {
        return Err(bad(c, format!("another automatic door dimension already tracks door {door_id} (dimension {other_id})")));
    }
    Ok(())
}

/// Keeps automatic door-position dimensions placed after an undoable command: only when the door, its host
/// wall or a wall on the door's level changed (in `before` or the current model). Best-effort: a failed plan or
/// an invalid dimension leaves the old references in place and never fails the command. Locked or equal
/// dimensions aren't moved.
pub(crate) fn keep(s: &mut Session, before: &Arc<Model>, _verified: bool) {
    let updates: Vec<(Id, Vec<crate::model::Reference>, crate::geom::P2)> = {
        let model: &Model = &s.model;
        let changed = model.changed_since(before);
        let all = matches!(changed, crate::ids::Changed::All);
        let changed_ids: BTreeSet<Id> = match changed {
            crate::ids::Changed::Ids(ids) => ids,
            crate::ids::Changed::All => BTreeSet::new(),
        };
        let auto_dims: Vec<(Id, Guid)> = model
            .elements
            .iter()
            .filter_map(|(id, e)| match e {
                Element::Dimension(d) => match &d.auto {
                    Some(AutoDimension::DoorPosition { door }) => Some((*id, *door)),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        if auto_dims.is_empty() {
            return;
        }
        let mut updates = Vec::new();
        for (dim_id, door_guid) in auto_dims {
            let Some(Element::Dimension(d)) = model.elements.get(dim_id) else { continue };
            if d.equal || !d.locked.is_empty() {
                continue;
            }
            let Some(door_id) = model.elements.id(door_guid) else { continue };
            let Some(Element::Door(o)) = model.elements.get(door_id) else { continue };
            let current_host = model.elements.id(o.host);
            let before_door_id = before.elements.id(door_guid);
            let before_host = before_door_id.and_then(|did| match before.elements.get(did) {
                Some(Element::Door(bo)) => before.elements.id(bo.host),
                _ => None,
            });
            let mut relevant = all;
            if !relevant {
                if changed_ids.contains(&door_id) || before_door_id.is_some_and(|id| changed_ids.contains(&id)) {
                    relevant = true;
                }
                if current_host.is_some_and(|id| changed_ids.contains(&id)) || before_host.is_some_and(|id| changed_ids.contains(&id)) {
                    relevant = true;
                }
            }
            if !relevant {
                let levels: BTreeSet<Guid> = [
                    current_host.and_then(|id| model.elements.get(id)).and_then(|e| match e {
                        Element::Wall(w) => Some(w.level),
                        _ => None,
                    }),
                    before_host.and_then(|id| before.elements.get(id)).and_then(|e| match e {
                        Element::Wall(w) => Some(w.level),
                        _ => None,
                    }),
                ]
                .into_iter()
                .flatten()
                .collect();
                for id in &changed_ids {
                    let here = matches!(model.elements.get(*id), Some(Element::Wall(w)) if levels.contains(&w.level));
                    let was = matches!(before.elements.get(*id), Some(Element::Wall(w)) if levels.contains(&w.level));
                    if here || was {
                        relevant = true;
                        break;
                    }
                }
            }
            if !relevant {
                continue;
            }
            let plan = crate::commands::door_plan::plan_door(model, door_id, false, Some(dim_id));
            if plan.ok
                && let Some(at) = plan.at
            {
                updates.push((dim_id, plan.refs, at));
            }
        }
        updates
    };
    if updates.is_empty() {
        return;
    }
    let m = s.model_mut();
    for (dim_id, refs, at) in updates {
        if let Some(Element::Dimension(d)) = m.elements.get_mut(dim_id) {
            d.refs = refs;
            d.at = at;
        }
    }
}
