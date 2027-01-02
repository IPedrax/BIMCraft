//! Parameter transfer, as Archicad's pipette and syringe: what one element hands another of its category is its settings, never
//! where it is, its shape, what it is attached to or what tells it apart. `pick_up_settings` reads them ([`settings`]), and
//! `inject_settings` gives others those they don't have yet ([`changes`]).

use serde_json::{Map, Value, json};

use crate::commands::{bad, element_id, ids_param, modify};
use crate::engine::Session;
use crate::ids::Guid;
use crate::model::{Element, Id, Model, Tag, Wall};
use crate::{phasing, window_units};

/// Values of parameters that say which element it is, or which it belongs with: they stay its own.
const OWN: [&str; 4] = ["Element ID", "Mark", phasing::OPTION, window_units::WINDOW_UNIT];

/// How many levels up its top is, in place of its `top_level`: on another storey the same count is another level.
pub const TOP_STOREYS: &str = "top_storeys";

/// The settings of `category` besides its type and its parameters, each with what it is where a file leaves it out; none for
/// what is no element of the building or of a drawing: a view, a sheet, a file, a group.
fn extras(category: &str) -> Option<Vec<(&'static str, Value)>> {
    let (off, zero) = (|| json!(false), || json!(0.0));
    Some(match category {
        "wall" => vec![
            ("location", json!("centre")),
            ("slant", zero()),
            ("room_bounding", json!(true)),
            ("base_offset", zero()),
            ("top_offset", zero()),
        ],
        "column" | "structuralcolumn" | "footing" => {
            vec![("room_bounding", json!(true)), ("base_offset", zero()), ("top_offset", zero())]
        }
        "floor" => {
            vec![("offset", zero()), ("structural", off()), ("exterior", off()), ("pattern_angle", zero()), ("pattern_scale", json!(1.0))]
        }
        "ceiling" => vec![("offset", zero()), ("pattern_angle", zero()), ("pattern_scale", json!(1.0))],
        "roof" | "soffit" => vec![("offset", zero())],
        "toposolid" => vec![("interval", json!(1000.0)), ("pattern_angle", zero()), ("pattern_scale", json!(1.0))],
        "door" | "window" => vec![("sill", zero()), ("slanted", off())],
        "beam" | "stripfooting" => vec![("justify", json!("top"))],
        "pipe" | "duct" | "conduit" | "cabletray" | "irrigationpipe" => {
            vec![("justify", json!("top")), ("system", json!("")), ("size", Value::Null)]
        }
        "text" => {
            vec![("override_format", off()), ("line_spacing", Value::Null), ("paragraph_spacing", Value::Null)]
        }
        "line" => vec![("style", json!("")), ("insulation", Value::Null)],
        "region" => vec![("line_style", Value::Null), ("pattern_angle", zero())],
        "sheet" | "viewport" | "schedule" | "planview" | "detail" | "drafting" | "view3d" | "section" | "elevation" | "link"
        | "pointcloud" | "cadimport" | "image" | "projectinfo" | "modelgroup" | "detailgroup" | "array" | "level" | "scopebox"
        | "dormercut" | "panelschedule" | "columnschedule" | "rebardetail" | "table" | "graphiclegend" | "circuit" | "toposurface" => {
            return None;
        }
        _ => Vec::new(),
    })
}

/// The settings of element `id`, by field, each whether the file writes it or not; none for what has none to give.
pub fn settings(m: &Model, id: Id) -> Option<Map<String, Value>> {
    let e = m.elements.get(id)?;
    // A shared nested instance is what its host's family says.
    if matches!(e, Element::Nested(_)) {
        return None;
    }
    let extras = extras(e.category())?;
    let Value::Object(all) = serde_json::to_value(e).ok()? else { return None };
    let mut out: Map<String, Value> = Map::new();
    if let Some(name) = all.get("type").filter(|t| t.as_str().is_some_and(|t| !t.is_empty())) {
        out.insert("type".into(), name.clone());
    }
    if matches!(e, Element::Component(_) | Element::Door(_) | Element::Window(_)) {
        out.insert("family".into(), all.get("family").cloned().unwrap_or(Value::Null));
    }
    for (key, unsaid) in extras {
        out.insert(key.to_owned(), all.get(key).cloned().unwrap_or(unsaid));
    }
    // A room's parameters are what the room is.
    if let Some(params) = e.params().filter(|_| !matches!(e, Element::Room(_) | Element::UnplacedRoom(_))) {
        let shared: Map<String, Value> =
            params.iter().filter(|(k, _)| !OWN.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect();
        out.insert("params".into(), Value::Object(shared));
    }
    match e {
        Element::Wall(w) => top(m, w.level, w.top_level, wall_height(m, w), &mut out),
        Element::Column(c) | Element::StructuralColumn(c) => {
            let height = match c.top_level {
                Some(t) => m.elevation(t) + c.top_offset - m.elevation(c.level) - c.base_offset,
                None => c.height,
            };
            top(m, c.level, c.top_level, height, &mut out);
        }
        _ => {}
    }
    (!out.is_empty()).then_some(out)
}

fn wall_height(m: &Model, w: &Wall) -> f64 {
    match w.top_level {
        Some(t) => m.elevation(t) + w.top_offset - m.own_base(w),
        None => w.height,
    }
}

/// Where a top is: so many levels up, or at a height. The height is told of both, for a storey with not so many over it.
fn top(m: &Model, level: Guid, to: Option<Guid>, height: f64, out: &mut Map<String, Value>) {
    out.insert("height".into(), json!(height));
    out.insert(TOP_STOREYS.into(), json!(to.and_then(|to| storeys_up(m, level, to))));
}

fn storeys_up(m: &Model, from: Guid, to: Guid) -> Option<usize> {
    let levels = m.levels();
    let at = |g: Guid| levels.iter().position(|(id, _)| m.guid(*id) == g);
    at(to)?.checked_sub(at(from)?).filter(|n| *n > 0)
}

/// The level `storeys` over `level`.
pub fn level_up(m: &Model, level: Guid, storeys: usize) -> Option<Guid> {
    let levels = m.levels();
    let at = levels.iter().position(|(id, _)| m.guid(*id) == level)?;
    levels.get(at.checked_add(storeys)?).map(|(id, _)| m.guid(*id))
}

/// What `modify` is to change of element `id` to give it `given` ([`settings`] of another of its category): only what it hasn't
/// yet. An error names a field that is no setting of its category.
pub fn changes(m: &Model, id: Id, given: &Map<String, Value>) -> Result<Map<String, Value>, String> {
    let (Some(e), Some(own)) = (m.elements.get(id), settings(m, id)) else {
        return Err(format!("element {id} has no settings to give it"));
    };
    let mut out = Map::new();
    for (key, value) in given {
        if key != "type" && !own.contains_key(key) {
            return Err(format!("`{key}` is not a setting of a {}", e.category()));
        }
        if own.get(key) == Some(value) || matches!(key.as_str(), "height" | TOP_STOREYS) {
            continue;
        }
        let value = match (value, own.get(key)) {
            // Whole, not laid over: what the other one hasn't goes.
            (Value::Object(new), Some(Value::Object(old))) if key == "params" => {
                let mut all: Map<String, Value> = old.keys().map(|k| (k.clone(), Value::Null)).collect();
                all.extend(new.iter().filter(|(k, _)| !OWN.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())));
                Value::Object(all)
            }
            _ => value.clone(),
        };
        out.insert(key.clone(), value);
    }
    let level = match e {
        Element::Wall(w) => Some((w.level, w.top_level)),
        Element::Column(c) | Element::StructuralColumn(c) => Some((c.level, c.top_level)),
        _ => None,
    };
    if let Some((level, now)) = level
        && let Some(storeys) = given.get(TOP_STOREYS)
    {
        let to = match storeys {
            Value::Null => None,
            n => {
                let n = n.as_u64().and_then(|n| usize::try_from(n).ok()).filter(|n| *n > 0);
                level_up(m, level, n.ok_or_else(|| format!("`{TOP_STOREYS}` is a count of levels above 0, or null"))?)
            }
        };
        if to != now {
            out.insert("top_level".into(), json!(to));
        }
        if to.is_none() {
            // At a height of its own the offset from a level has nothing to be from.
            out.remove("top_offset");
            if let Some(h) = given.get("height").filter(|h| to != now || own.get("height") != Some(h)) {
                out.insert("height".into(), h.clone());
            }
        }
    }
    Ok(out)
}

fn tag_takes(m: &Model, t: &Tag, settings: &Map<String, Value>) -> bool {
    let of = |name: &str| m.tag_types.get(name).map(|t| t.of.as_str());
    let Some(new) = settings.get("type").and_then(Value::as_str).and_then(of) else { return true };
    t.type_name.as_deref().and_then(of) == Some(new)
        || m.tag_kinds(t.host).iter().any(|k| k == new)
        || m.elements.get(t.host).is_some_and(|host| host.category() == new)
}

/// Whether `e` takes settings picked up of `category`: of its filed category, and, a column, a family's or not as they are; a tag, a
/// type for what it names.
fn takes(m: &Model, e: &Element, category: &str, settings: &Map<String, Value>) -> bool {
    let of_family = settings.get("family").is_some_and(Value::is_string);
    let named = match e {
        Element::Tag(t) => tag_takes(m, t, settings),
        _ => true,
    };
    named
        && m.filed_category(e) == category
        && !matches!(e, Element::Nested(_))
        && (category != "column" || !settings.contains_key("type") || matches!(e, Element::Component(_)) == of_family)
}

fn picked(c: &str, m: &Model, id: Id) -> Result<Value, String> {
    let e = m.elements.get(id).ok_or_else(|| bad(c, format!("no element {id}")))?;
    let settings = settings(m, id).ok_or_else(|| bad(c, format!("a {} has no settings to pick up", e.category())))?;
    Ok(json!({"category": m.filed_category(e), "settings": settings}))
}

pub(crate) fn pick_up(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "pick_up_settings";
    let from = p.get("from").ok_or_else(|| bad(c, "`from` (an element id or GUID) is required"))?;
    picked(c, &s.model, element_id(c, &s.model, from)?)
}

pub(crate) fn inject(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "inject_settings";
    let m = &s.model;
    let given = match (p.get("from"), p.get("settings")) {
        (Some(from), None) => picked(c, m, element_id(c, m, from)?)?,
        (None, Some(_)) => p.clone(),
        _ => return Err(bad(c, "give `from` (an element id or GUID), or `category` and `settings` as `pick_up_settings` returns them")),
    };
    let category = given["category"].as_str().ok_or_else(|| bad(c, "`category` is required with `settings`"))?;
    let settings = given["settings"].as_object().ok_or_else(|| bad(c, "`settings` is an object, as `pick_up_settings` returns it"))?;
    let (matched, skipped): (Vec<Id>, Vec<Id>) =
        ids_param(c, m, p)?.into_iter().partition(|id| m.elements.get(*id).is_some_and(|e| takes(m, e, category, settings)));
    if matched.is_empty() {
        return Err(bad(c, format!("none of the elements is a {category} that takes these settings")));
    }
    let mut modified = Vec::new();
    for id in matched {
        let mut fields = changes(&s.model, id, settings).map_err(|e| bad(c, e))?;
        if fields.is_empty() {
            continue;
        }
        fields.insert("id".into(), json!(id));
        modify(s, &Value::Object(fields))?;
        modified.push(id);
    }
    Ok(json!({"modified": modified, "skipped": skipped}))
}
