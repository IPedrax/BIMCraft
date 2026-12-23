//! The parameters every project has a field for from the start: Type Mark, a short name for a type (W1 for every wall of one
//! build-up), and Mark and Comments, an element's own. Tags and schedules read them like any other. Each is a project
//! parameter of text under a GUID of its own that is the same in every project, so files that both have it agree on it, and is
//! made with the first value given, so a project that uses none holds nothing for it. Doors, windows, fascias and bars hold
//! their Mark themselves (`Opening.mark`), as they did.

use std::borrow::Cow;

use bimcraft_i18n::msg;
use serde_json::Value;

use crate::library::{Entry, Kind as LibKind};
use crate::model::{Element, Guid, Id, Model, ParameterKind, ProjectParameter, Scope};

/// What it is called until the project renames it.
pub const TYPE_MARK: &str = msg!("Type Mark");
/// An element's own mark, where its category has none of its own.
pub const MARK: &str = msg!("Mark");
/// What is noted of an element.
pub const COMMENTS: &str = msg!("Comments");

/// The type mark's GUID in every project.
pub const GUID: Guid = Guid::from_u128(0x6e95_08c5_5666_449c_b72c_8473_9fe8_933f);
/// The mark's.
pub const MARK_GUID: Guid = Guid::from_u128(0x2f0a_7c1e_93d4_4b68_8e15_d07b_64ac_f921);
/// The comments'.
pub const COMMENTS_GUID: Guid = Guid::from_u128(0xb1d3_5e80_27fa_4c96_a4e2_185c_9f3b_706d);

/// A parameter every project has.
pub struct Given {
    /// Its name until the project renames it: in English, as every field's is, by which a tag type or a schedule may name it
    /// before the parameter is there.
    pub name: &'static str,
    pub guid: Guid,
    pub scope: Scope,
    /// What it says it is, in the project's language where that has it.
    says: &'static str,
    pub categories: &'static [&'static str],
}

impl Given {
    /// The parameter it is in `m`, for its categories.
    pub fn parameter(&self, m: &Model) -> ProjectParameter {
        let mut categories: Vec<String> = self.categories.iter().map(ToString::to_string).collect();
        categories.sort();
        ProjectParameter {
            kind: ParameterKind::Text,
            categories,
            description: m.language.word(self.says).into(),
            group: crate::family::Under::read("Identity Data"),
            scope: self.scope,
            ..ProjectParameter::default()
        }
    }
}

/// All of them.
pub static ALL: [Given; 3] = [
    Given {
        name: TYPE_MARK,
        guid: GUID,
        scope: Scope::Type,
        says: msg!("A short name for the type, which tags and schedules show"),
        categories: &CATEGORIES,
    },
    Given {
        name: MARK,
        guid: MARK_GUID,
        scope: Scope::Instance,
        says: msg!("A short name for this one, which tags and schedules show"),
        categories: &MARKED,
    },
    Given {
        name: COMMENTS,
        guid: COMMENTS_GUID,
        scope: Scope::Instance,
        says: msg!("What there is to say of this one"),
        categories: &COMMENTED,
    },
];

/// The categories whose types have a mark.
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

/// The categories whose elements have a Mark by this: every built one but rooms, which have a number, and those that hold
/// one of their own.
const MARKED: [&str; 24] = [
    "wall",
    "floor",
    "hardscape",
    "ceiling",
    "roof",
    "toposolid",
    "column",
    "component",
    "stair",
    "ramp",
    "railing",
    "mass",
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

/// The categories whose elements have Comments: every built one, and rooms.
const COMMENTED: [&str; 28] = [
    "wall",
    "floor",
    "hardscape",
    "ceiling",
    "roof",
    "toposolid",
    "door",
    "window",
    "room",
    "column",
    "component",
    "stair",
    "ramp",
    "railing",
    "mass",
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
    "cable",
    "curb",
];

/// Those of category `cat` a project has no parameter for yet: fields all the same, with no values.
pub fn unset_of<'a>(m: &'a Model, cat: &'a str) -> impl Iterator<Item = &'static Given> + 'a {
    ALL.iter().filter(move |g| unset(m, cat, g.name))
}

/// Whether `name` is one of these for category `cat` in a project that has no parameter for it yet. One the project made for
/// itself under the name is what the name means, for its categories; and for no other where it is of another kind.
pub fn unset(m: &Model, cat: &str, name: &str) -> bool {
    ALL.iter().any(|g| {
        g.name == name
            && g.categories.contains(&cat)
            && m.library.by_guid(g.guid).is_none()
            && m.parameters
                .get(name)
                .is_none_or(|p| p.scope == g.scope && p.kind == ParameterKind::Text && !p.categories.iter().any(|c| c == cat))
    })
}

/// What the project calls the one of these first called `name`: that, until it is renamed.
pub(crate) fn named<'a>(m: &'a Model, name: &'a str) -> Option<&'a str> {
    let g = ALL.iter().find(|g| g.name == name)?;
    Some(m.library.by_guid(g.guid).map_or(name, |(_, e)| e.name.as_str()))
}

/// Whether parameter `name` is one of these by its first name, not one the project made or renamed: the app's own word, which an
/// interface may translate.
pub fn is_given(m: &Model, name: &str) -> bool {
    ALL.iter().any(|g| g.name == name && m.library.by_guid(g.guid).map_or(!m.parameters.contains_key(name), |(_, e)| e.name == name))
}

/// `p`, a command's parameters, where the project calls one of these something else now: wherever they name a field or a
/// parameter, "Type Mark" is that one. Every doc gives it that name, and so does an agent's script. A parameter the project
/// has under the very name is what the name means.
pub(crate) fn read<'a>(m: &Model, p: &'a Value) -> Cow<'a, Value> {
    let mut p = Cow::Borrowed(p);
    for g in &ALL {
        if let Some((_, e)) = m.library.by_guid(g.guid)
            && e.kind == LibKind::Parameter
            && e.name != g.name
            && !m.parameters.contains_key(g.name)
        {
            p = Cow::Owned(renamed(p.into_owned(), g.name, &e.name));
        }
    }
    p
}

/// `p` with `now` wherever it names field or parameter `was`.
fn renamed(mut p: Value, was: &str, now: &str) -> Value {
    let swap = |v: Option<&mut Value>| {
        if let Some(v) = v.filter(|v| v.as_str() == Some(was)) {
            *v = Value::String(now.to_string());
        }
    };
    swap(p.get_mut("label"));
    for key in ["values", "params"] {
        if let Some(values) = p.get_mut(key).and_then(Value::as_object_mut)
            && let Some(v) = values.remove(was)
        {
            values.insert(now.to_string(), v);
        }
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
    p
}

/// Why category `cat` can't have `name`, one of these, where the project has a parameter of another sort under the name.
pub(crate) fn in_the_way(m: &Model, cat: &str, name: &str) -> Option<String> {
    let g = ALL.iter().find(|g| g.name == name && g.categories.contains(&cat))?;
    let p = m.parameters.get(name).filter(|p| p.scope != g.scope || p.kind != ParameterKind::Text)?;
    let whose = if g.scope == Scope::Type { "types" } else { "elements" };
    (!p.categories.iter().any(|c| c == cat))
        .then(|| format!("the project has a parameter `{name}` that isn't text of the {whose}; rename it first"))
}

/// Make parameter `name`, one of these, for a type or an element of `cat` about to be given its first value; one the project
/// made for itself under the name is that one, for this category too.
pub(crate) fn declare(m: &mut Model, cat: &str, name: &str) -> Result<(), String> {
    let Some(g) = ALL.iter().find(|g| g.name == name) else { return Ok(()) };
    if let Some(why) = in_the_way(m, cat, name) {
        return Err(why);
    }
    if let Some(p) = m.parameters.get_mut(name) {
        p.categories.push(cat.to_string());
        p.categories.sort();
        return Ok(());
    }
    let p = g.parameter(m);
    make(m, name, g.guid, p)
}

/// Add parameter `p` as `name`, under the GUID it has in every project.
pub(crate) fn make(m: &mut Model, name: &str, guid: Guid, p: ProjectParameter) -> Result<(), String> {
    if m.parameters.len() >= crate::model::MAX_PROJECT_PARAMETERS {
        return Err("the project has as many parameters as it holds".into());
    }
    m.parameters.insert(name.into(), p);
    let id = m.fresh_library_id();
    m.library.insert(id, Entry { kind: LibKind::Parameter, name: name.into(), guid })
}

/// Which of these `params`, values `ids` are about to be given, need making first: each with the category it is for. What an
/// element's own family has under the name is the family's.
pub(crate) fn asked<'a>(m: &'a Model, ids: &[Id], params: &Value) -> Vec<(&'a str, &'static str)> {
    let given: Vec<&'static Given> = ALL.iter().filter(|g| params.get(g.name).is_some_and(|v| !v.is_null())).collect();
    let mut out = Vec::new();
    if given.is_empty() {
        return out;
    }
    for e in ids.iter().filter_map(|id| m.elements.get(*id)) {
        let cat: &str = m.parameter_category(e);
        for g in given.iter().filter(|g| g.scope == Scope::Instance) {
            let familys = |e: &Element| m.family_of(e).is_some_and(|f| f.parameters.iter().any(|p| p.name == g.name));
            if !out.contains(&(cat, g.name)) && unset(m, cat, g.name) && !familys(e) {
                out.push((cat, g.name));
            }
        }
    }
    out
}
