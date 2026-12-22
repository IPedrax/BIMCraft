//! Type Mark: a short name for a type (W1 for every wall of one build-up), which tags and schedules read from each element of
//! the type. It is a project parameter like any other, of text and of the types, under a GUID of its own that is the same in
//! every project, so files that both have it agree on it. A project has the field from the start, and the parameter from the
//! first type given a mark, so one that uses none holds nothing for it.

use bimcraft_i18n::msg;

use crate::library::{Entry, Kind as LibKind};
use crate::model::{Guid, Model, ParameterKind, ProjectParameter, Scope};

/// What it is called until the project renames it.
pub const TYPE_MARK: &str = msg!("Type Mark");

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
        description: "A short name for the type, which tags and schedules show".into(),
        group: crate::family::Under::read("Identity Data"),
        scope: Scope::Type,
        ..ProjectParameter::default()
    };
    m.parameters.insert(TYPE_MARK.into(), p);
    let id = m.fresh_library_id();
    m.library.insert(id, Entry { kind: LibKind::Parameter, name: TYPE_MARK.into(), guid: GUID })
}
