//! The framing commands: `frame`, `unframe`, `framing` and `framing_member`. The members themselves are worked out in
//! `crate::framing`.

use serde_json::{Value, json};

use crate::commands::bad;
use crate::engine::Session;
use crate::framing::edit::{MAX_EDITS, MAX_PLIES, MAX_SECTION, MemberEdit};
use crate::framing::*;
use crate::model::{Element, Id, Model};

pub(crate) fn frame(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "frame";
    crate::commands::only(c, p, &["id", "ids", "type", "angle"])?;
    let ids = hosts_of(c, &s.model, p)?;
    let given = crate::commands::string(c, p, "type")?;
    // One of the types a new project starts with, which an older project lacks: made as a new project has it.
    if let Some(n) = given.clone()
        && !s.model.types.framing.contains_key(&n)
        && let Some(preset) = preset(&s.model, &n)
    {
        s.model_mut().types.framing.insert(n, preset);
    }
    if let Some(n) = given.as_ref().filter(|n| !s.model.types.framing.contains_key(*n)) {
        let names: Vec<&str> = s.model.types.framing.keys().map(String::as_str).collect();
        return Err(bad(
            c,
            format!("there is no framing type `{n}` (there are: {}); make it with `type` {{category: framing, name}}", names.join(", ")),
        ));
    }
    let angle = match p.get("angle") {
        None | Some(Value::Null) => None,
        Some(v) => Some(
            v.as_f64()
                .filter(|a| a.is_finite() && a.abs() <= 3600.0)
                .ok_or_else(|| bad(c, "`angle` is the way a floor's joists run, degrees from +x (east), a number from -3600 to 3600"))?,
        ),
    };
    let m = s.model_mut();
    if given.is_none()
        && m.types.framing.is_empty()
        && let Some(t) = preset(m, DEFAULT_TYPE)
    {
        m.types.framing.insert(DEFAULT_TYPE.into(), t);
    }
    let name = given.or_else(|| m.default_type("framing").map(String::from)).unwrap_or_else(|| DEFAULT_TYPE.into());
    // A wall's framing is its type's; a floor's and a roof's is their own, unless their type frames them and they don't.
    let wall_types: std::collections::BTreeSet<String> = ids.iter().filter_map(|id| m.wall(*id)).map(|w| w.type_name.clone()).collect();
    for t in &wall_types {
        mark_framed(m, t);
        if let Some(wt) = m.types.wall.get_mut(t) {
            wt.framing = Some(name.clone());
        }
    }
    sync_wall_types(m);
    for id in &ids {
        match m.elements.get_mut(*id) {
            Some(Element::Wall(_)) => {}
            Some(Element::Floor(f)) => {
                f.framing = Some(name.clone());
                if angle.is_some() {
                    f.framing_angle = angle;
                }
            }
            Some(Element::Roof(r)) => r.framing = Some(name.clone()),
            _ => {}
        }
    }
    let (mut total, mut warnings) = (0, Vec::new());
    // Every wall of the types framed: one that can't be (curved, too long) is left unframed, and said.
    let walls: Vec<Id> = m
        .elements
        .iter()
        .filter_map(|(id, e)| match e {
            Element::Wall(w) if wall_types.contains(&w.type_name) => Some(*id),
            _ => None,
        })
        .collect();
    for id in ids.iter().filter(|id| m.wall(**id).is_none()).chain(&walls) {
        let who = named(m, *id);
        match of(m, *id) {
            Ok(Some(f)) => {
                total += f.members.len();
                warnings.extend(f.warnings.into_iter().map(|w| format!("{who}: {w}")));
            }
            Ok(None) => {}
            Err(e) if m.wall(*id).is_some() => warnings.push(format!("{who} isn't framed: {e}")),
            Err(e) => return Err(bad(c, format!("{who}: {e}"))),
        }
    }
    Ok(json!({"ids": ids, "type": name, "wall_types": wall_types, "members": total, "warnings": warnings}))
}

/// `unframe`: walls (their types: every wall of each), floors and roofs framed no more.
pub(crate) fn unframe(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "unframe";
    crate::commands::only(c, p, &["id", "ids"])?;
    let ids = hosts_of(c, &s.model, p)?;
    let m = s.model_mut();
    let wall_types: std::collections::BTreeSet<String> = ids.iter().filter_map(|id| m.wall(*id)).map(|w| w.type_name.clone()).collect();
    for t in &wall_types {
        if let Some(wt) = m.types.wall.get_mut(t) {
            wt.framing = None;
        }
    }
    for id in &ids {
        match m.elements.get_mut(*id) {
            Some(Element::Wall(_)) => {}
            Some(Element::Floor(f)) => f.framing = None,
            Some(Element::Roof(r)) => r.framing = None,
            _ => {}
        }
    }
    Ok(json!({"ids": ids}))
}

/// `framing`: a framed host's members and its cut list.
pub(crate) fn query(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "framing";
    crate::commands::only(c, p, &["id"])?;
    let m = &s.model;
    let ids = hosts_of(c, m, p)?;
    let [id] = ids[..] else { return Err(bad(c, "`id`, one wall, floor or roof, is required")) };
    let who = named(m, id);
    let f = of(m, id).map_err(|e| bad(c, format!("{who}: {e}")))?.ok_or_else(|| bad(c, format!("{who} isn't framed: `frame` it")))?;
    let cuts: Vec<Value> = f
        .cut_list()
        .into_iter()
        .map(|r| json!({"role": r.role, "section": r.section, "plies": r.plies, "length": r.length, "stock": r.stock, "count": r.count}))
        .collect();
    let mut out = json!({
        "units": "mm", "host": f.host, "id": id, "type": f.type_name, "layer": f.layer, "material": f.material,
        "origin": [f.origin.0, f.origin.1], "x_axis": [f.x_axis.0, f.x_axis.1], "depth_axis": [f.depth_axis().0, f.depth_axis().1],
        "members": f.members.iter().map(|m| member_json(&f, m)).collect::<Vec<_>>(), "cut_list": cuts, "warnings": f.warnings,
    });
    if let Some(w) = m.wall(id).filter(|w| !w.framing_edits.is_empty()) {
        out["edits"] = serde_json::to_value(&w.framing_edits).unwrap_or(Value::Null);
    }
    if let Some(span) = f.span {
        let supports: Vec<Id> = f.supports.iter().filter_map(|g| m.elements.id(*g)).collect();
        out["supports"] = json!(supports);
        out["span"] = json!(mm(span));
    }
    match m.elements.get(id) {
        Some(Element::Floor(_)) => out["angle"] = json!(mm(f.x_axis.1.atan2(f.x_axis.0).to_degrees())),
        // A roof's slopes, each with its frame (its members' `frame`) and how steep it is.
        Some(Element::Roof(r)) => {
            let faces = roof::faces(m, r).unwrap_or_default();
            out["faces"] = json!(
                faces
                    .iter()
                    .map(
                        |f| json!({"index": f.index, "origin": [f.origin.0, f.origin.1], "x_axis": [f.x.0, f.x.1], "slope": mm(f.slope())})
                    )
                    .collect::<Vec<_>>()
            );
        }
        _ => {}
    }
    Ok(out)
}
pub(crate) fn command(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "framing_member";
    crate::commands::only(c, p, &["id", "key", "keys", "section", "plies", "exclude", "reset"])?;
    let m = &s.model;
    let ids = super::ids_param(c, m, p)?;
    let [id] = ids[..] else { return Err(bad(c, "`id`, one framed wall, is required")) };
    let w = m.wall(id).ok_or_else(|| bad(c, format!("{id} isn't a wall: only a wall's framing members are edited one by one")))?;
    if m.wall_framing(w).is_none() {
        return Err(bad(c, format!("wall {id} isn't framed: `frame` it first")));
    }
    let mut keys: Vec<String> = match (p.get("key"), p.get("keys")) {
        (Some(k), None) => vec![k.as_str().ok_or_else(|| bad(c, "`key` is a member's key, as `framing` lists it"))?.to_string()],
        (None, Some(Value::Array(ks))) => ks
            .iter()
            .map(|k| k.as_str().map(String::from).ok_or_else(|| bad(c, "`keys` are members' keys, as `framing` lists them")))
            .collect::<Result<_, _>>()?,
        _ => return Err(bad(c, "give `key`, one member's key, or `keys`, a list of them, as `framing` lists them")),
    };
    keys.dedup();
    if keys.is_empty() || keys.len() > MAX_EDITS {
        return Err(bad(c, format!("1 to {MAX_EDITS} keys")));
    }
    let section = match p.get("section") {
        None | Some(Value::Null) => None,
        Some(v) => {
            let a: Vec<f64> = v.as_array().map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
            match a[..] {
                [t, d] if [t, d].iter().all(|x| x.is_finite() && *x >= 1.0 && *x <= MAX_SECTION) => Some([t, d]),
                _ => return Err(bad(c, format!("`section` is [thickness, depth], each 1 to {MAX_SECTION} mm"))),
            }
        }
    };
    let plies = match p.get("plies") {
        None | Some(Value::Null) => None,
        Some(v) => Some(
            v.as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .filter(|n| (1..=MAX_PLIES).contains(n))
                .ok_or_else(|| bad(c, format!("`plies` is a whole number from 1 to {MAX_PLIES}")))?,
        ),
    };
    let flag = |k: &str| match p.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(bad(c, format!("`{k}` is true or false"))),
    };
    let (exclude, reset) = (flag("exclude")?, flag("reset")?.unwrap_or(false));
    if !reset && section.is_none() && plies.is_none() && exclude.is_none() {
        return Err(bad(c, "give `section`, `plies`, `exclude` or `reset`"));
    }
    // Every key must name a member the wall has, as it is framed without its edits; a reset may name an edit that sleeps.
    let all = crate::framing::unedited(m, id).map_err(|e| bad(c, format!("wall {id}: {e}")))?.map(|f| f.members).unwrap_or_default();
    let edited = |k: &String| reset && w.framing_edits.iter().any(|e| &e.key == k);
    if let Some(k) = keys.iter().find(|k| !all.iter().any(|x| &x.key == *k) && !edited(k)) {
        return Err(bad(c, format!("wall {id} has no framing member `{k}`; `framing {{id: {id}}}` lists its members' keys")));
    }
    let Some(crate::model::Element::Wall(w)) = s.model_mut().elements.get_mut(id) else { return Err(bad(c, "no such wall")) };
    for k in &keys {
        let at = w.framing_edits.iter().position(|e| &e.key == k);
        let mut e = at.map(|i| w.framing_edits[i].clone()).unwrap_or_else(|| MemberEdit { key: k.clone(), ..MemberEdit::default() });
        if reset {
            e = MemberEdit { id: e.id, guid: e.guid, key: k.clone(), ..MemberEdit::default() };
        }
        if section.is_some() {
            e.section = section;
        }
        if plies.is_some() {
            e.plies = plies;
        }
        if let Some(x) = exclude {
            e.excluded = x;
        }
        match (at, e.is_empty()) {
            (Some(i), true) => {
                w.framing_edits.remove(i);
            }
            (Some(i), false) => w.framing_edits[i] = e,
            (None, false) => w.framing_edits.push(e),
            (None, true) => {}
        }
    }
    let m = &s.model;
    let f = crate::framing::wall(m, id).map_err(|e| bad(c, format!("wall {id}: {e}")))?;
    let members: Vec<Value> = f
        .as_ref()
        .map(|f| f.members.iter().filter(|x| keys.contains(&x.key)).map(|x| crate::framing::member_json(f, x)).collect())
        .unwrap_or_default();
    let edits = m.wall(id).map(|w| serde_json::to_value(&w.framing_edits).unwrap_or(Value::Null)).unwrap_or(Value::Null);
    Ok(json!({"id": id, "members": members, "edits": edits, "warnings": f.map(|f| f.warnings.clone()).unwrap_or_default()}))
}

/// The walls, floors and roofs `ids` names: refused for anything else.
pub(crate) fn hosts_of(c: &str, m: &Model, p: &Value) -> Result<Vec<Id>, String> {
    let ids = super::ids_param(c, m, p)?;
    if let Some((id, e)) = ids
        .iter()
        .filter_map(|id| Some((*id, m.elements.get(*id)?)))
        .find(|(_, e)| !matches!(e, Element::Wall(_) | Element::Floor(_) | Element::Roof(_)))
    {
        return Err(bad(c, format!("{} {id} isn't a wall, a floor or a roof: only walls, floors and roofs are framed", e.category())));
    }
    Ok(ids)
}
