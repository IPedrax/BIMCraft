//! Type Mark: a short name for a type (W1 for every wall of one build-up), which tags and schedules read from each element of
//! the type. It is a project parameter like any other, of text and of the types, under a GUID of its own that is the same in
//! every project, so files that both have it agree on it. A project has the field from the start, and the parameter from the
//! first type given a mark, so one that uses none holds nothing for it.

use std::borrow::Cow;

use bimcraft_i18n::msg;
use serde_json::Value;

use crate::library::{Entry, Kind as LibKind};
use crate::model::{Guid, Model, ParameterKind, ProjectParameter, Scope};

/// What it is called until the project renames it.
pub const TYPE_MARK: &str = msg!("Type Mark");

/// What it says it is, in the project's language where that has it. Its name stays as every field's is, in English, by which a
/// tag type or a schedule may name it before the parameter is there.
const SAYS: &str = msg!("A short name for the type, which tags and schedules show");

/// The parameter's GUID in every project.
pub const GUID: Guid = Guid::from_u128(0x6e95_08c5_5666_449c_b72c_8473_9fe8_933f);

/// The categories whose types have one.
pub const CATEGORIES: [&str; 22] = [
    "wall",
    "floor",
    "ceiling",
    "roof",
    "toposolid",
    "door",
    "window",
    "column",
    "component",
    "railing",
    "structuralcolumn",
    "footing",
    "beam",
    "stripfooting",
    "pipe",
    "duct",
    "conduit",
    "cabletray",
    "wire",
    "downconductor",
    "groundconductor",
    "curb",
];

/// Whether `name` is the type mark of category `cat` in a project that has no parameter for it yet.
pub fn unset(m: &Model, cat: &str, name: &str) -> bool {
    name == TYPE_MARK
        && CATEGORIES.contains(&cat)
        && m.library.by_guid(GUID).is_none()
        && !m.parameters.get(name).is_some_and(|p| p.categories.iter().any(|c| c == cat))
}

/// `p`, a command's parameters, where the project calls the type mark something else now: wherever they name a field or a
/// parameter, "Type Mark" is that one. Every doc gives it that name, and so does an agent's script. A parameter the project
/// has under the very name is what the name means.
pub(crate) fn read<'a>(m: &Model, p: &'a Value) -> Cow<'a, Value> {
    let now = match m.library.by_guid(GUID) {
        Some((_, e)) if e.kind == LibKind::Parameter && e.name != TYPE_MARK && !m.parameters.contains_key(TYPE_MARK) => &e.name,
        _ => return Cow::Borrowed(p),
    };
    let mut p = p.clone();
    let swap = |v: Option<&mut Value>| {
        if let Some(v) = v.filter(|v| v.as_str() == Some(TYPE_MARK)) {
            *v = Value::String(now.clone());
        }
    };
    swap(p.get_mut("label"));
    if let Some(values) = p.get_mut("values").and_then(Value::as_object_mut)
        && let Some(v) = values.remove(TYPE_MARK)
    {
        values.insert(now.clone(), v);
    }
    for (list, key) in [("fields", "name"), ("filters", "field"), ("sort", "field"), ("parts", "parameter")] {
        for v in p.get_mut(list).and_then(Value::as_array_mut).into_iter().flatten() {
            if v.is_object() {
                // A calculated field is called what it is called.
                if v.get("formula").is_none_or(Value::is_null) {
                    swap(v.get_mut(key));
                }
            } else {
                swap(Some(v));
            }
        }
    }
    Cow::Owned(p)
}

/// Make the parameter, for a type of `cat` about to be given its first mark; one the project made for itself under the name
/// is that one, for this category too.
pub(crate) fn declare(m: &mut Model, cat: &str) -> Result<(), String> {
    if let Some(p) = m.parameters.get_mut(TYPE_MARK) {
        if p.scope != Scope::Type || p.kind != ParameterKind::Text {
            return Err(format!("the project has a parameter `{TYPE_MARK}` that isn't text of the types; rename it first"));
        }
        p.categories.push(cat.to_string());
        p.categories.sort();
        return Ok(());
    }
    if m.parameters.len() >= crate::model::MAX_PROJECT_PARAMETERS {
        return Err("the project has as many parameters as it holds".into());
    }
    let mut categories: Vec<String> = CATEGORIES.iter().map(ToString::to_string).collect();
    categories.sort();
    let p = ProjectParameter {
        kind: ParameterKind::Text,
        categories,
        description: m.language.word(SAYS).into(),
        group: crate::family::Under::read("Identity Data"),
        scope: Scope::Type,
        ..ProjectParameter::default()
    };
    m.parameters.insert(TYPE_MARK.into(), p);
    let id = m.fresh_library_id();
    m.library.insert(id, Entry { kind: LibKind::Parameter, name: TYPE_MARK.into(), guid: GUID })
}
