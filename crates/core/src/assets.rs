//! The Asset Manager: what a project draws with, gathered in one place. Its materials, fill types (filled region types),
//! fill patterns, line patterns, line styles and pictures, each with its id, its GUID and where it is used: what names it,
//! and where that is.
//!
//! What uses an asset is read off the one list of what names what (`names.rs`), as Purge Unused, a rename and a delete read it,
//! each place by who holds it: an element (a detail line its style, a face painted its material), a type's layer, a family,
//! another asset (a material its picture and fill patterns, a fill type its patterns, a line style its pattern), a view
//! template's overrides or a group's member.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use crate::ids::Id;
use crate::library::{Entry, Kind};
use crate::model::Model;
use crate::names::{Holder, Part, Slot};

/// The kinds the Asset Manager lists, as `assets` names them, in the order its tabs have them.
pub const KINDS: [&str; 6] = ["materials", "fill_types", "fill_patterns", "line_patterns", "line_styles", "pictures"];

/// Their names, for an error.
pub const KIND_NAMES: &str = "materials, fill_types, fill_patterns, line_patterns, line_styles or pictures";

/// What `assets` lists besides, to look at: families and system types. A `.bima` doesn't hold them and `delete_assets` doesn't
/// take them; they come in from a library (`starters`).
pub const LISTED: [&str; 2] = ["families", "types"];

/// The library kind each of [`KINDS`] is.
fn library_kind(kind: &str) -> Option<Kind> {
    Some(match kind {
        "materials" => Kind::Material,
        "fill_types" => Kind::FilledRegionType,
        "fill_patterns" => Kind::FillPattern,
        "line_patterns" => Kind::LinePattern,
        "line_styles" => Kind::LineStyle,
        "pictures" => Kind::Picture,
        _ => return None,
    })
}

/// What uses an asset: who names it, and where that is.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum User {
    /// An element of the project, by id.
    Element(Id),
    /// A type, by its category and name; `what` says which part of it (a layer, its panel).
    Type {
        category: String,
        name: String,
        what: String,
    },
    Family(String),
    Material(String),
    FillType(String),
    LineStyle(String),
    GridType(String),
    /// A row of Object Styles, by its category's key.
    ObjectStyle(String),
    ViewTemplate(String),
    /// A named schedule style's appearance or field formatting.
    ScheduleStyle(String),
    /// A member of a group's type, detail or model.
    Group(String),
    /// What a phase filter draws a status with.
    PhaseOverride(String),
    /// Any other entry of the library.
    Entry {
        kind: Kind,
        name: String,
    },
    /// The project itself, by which setting.
    Project(String),
}

impl User {
    /// As `assets` answers it: `{kind, name}` or `{kind: element, id, category}`, with `what` where it says more.
    fn json(&self, m: &Model) -> Value {
        match self {
            User::Element(id) => {
                let category = m.elements.get(*id).map_or("", |e| e.category());
                json!({"kind": "element", "id": id, "category": category})
            }
            User::Type { category, name, what } => json!({"kind": "type", "category": category, "name": name, "what": what}),
            User::Family(n) => json!({"kind": "family", "name": n}),
            User::Material(n) => json!({"kind": "material", "name": n}),
            User::FillType(n) => json!({"kind": "fill_type", "name": n}),
            User::LineStyle(n) => json!({"kind": "line_style", "name": n}),
            User::GridType(n) => json!({"kind": "grid_type", "name": n}),
            User::ObjectStyle(c) => json!({"kind": "object_style", "category": c}),
            User::ViewTemplate(n) => json!({"kind": "view_template", "name": n}),
            User::ScheduleStyle(n) => json!({"kind": "schedule_style", "name": n}),
            User::Group(n) => json!({"kind": "group", "name": n}),
            User::PhaseOverride(n) => json!({"kind": "phase_override", "name": n}),
            User::Entry { kind, name } => json!({"kind": "entry", "entry": kind.label(), "name": name}),
            User::Project(setting) => json!({"kind": "project", "name": setting}),
        }
    }
}

impl User {
    /// The user a name's holder is.
    pub(crate) fn of(holder: &Holder, slot: Slot) -> User {
        let (kind, name) = match holder {
            Holder::Element(id) => return User::Element(*id),
            Holder::ScheduleStyle(n) => return User::ScheduleStyle(n.to_string()),
            Holder::ObjectStyle(category) => return User::ObjectStyle(category.to_string()),
            Holder::Phase(status) => return User::PhaseOverride(format!("{status:?}")),
            Holder::Project(setting) => return User::Project(setting.to_string()),
            Holder::Entry(kind, name) => (*kind, name.to_string()),
        };
        match kind {
            Kind::Type(category) => {
                let category = match category.as_str() {
                    "curtainpanel" => "curtain_panel",
                    "cornermullion" => "corner_mullion",
                    c => c,
                };
                let what = match slot.part {
                    Part::Layer(i) => format!("layer {}", i + 1),
                    Part::Is(what) => what.to_string(),
                };
                User::Type { category: category.into(), name, what }
            }
            Kind::Family => User::Family(name),
            Kind::Material => User::Material(name),
            Kind::FilledRegionType => User::FillType(name),
            Kind::LineStyle => User::LineStyle(name),
            Kind::GridType => User::GridType(name),
            Kind::ViewTemplate => User::ViewTemplate(name),
            Kind::DetailGroup | Kind::ModelGroup => User::Group(name),
            kind => User::Entry { kind: kind.clone(), name },
        }
    }
}

/// Who uses each asset of the project, by its kind and name: each user once, in order.
pub fn users(m: &Model) -> BTreeMap<(Kind, String), Vec<User>> {
    users_of(m, &|kind, _| library_kind_listed(kind))
}

/// Who uses the entry `name` of `kind`, whatever kind that is: each user once, in order.
pub fn users_of_entry(m: &Model, kind: &Kind, name: &str) -> Vec<User> {
    users_of(m, &|k, n| k == kind && n == name).into_values().next().unwrap_or_default()
}

/// Who uses the entries `wanted` picks, by kind and name: read off the one list ([`Model::names_mut`]).
/// ponytail: on a copy of the model, as `Model::library_uses` (the list takes `&mut`).
fn users_of(m: &Model, wanted: &dyn Fn(&Kind, &str) -> bool) -> BTreeMap<(Kind, String), Vec<User>> {
    let mut out: BTreeMap<(Kind, String), Vec<User>> = BTreeMap::new();
    // One holder's names come one after another, but an element's may name one entry twice (two faces of a paint).
    let mut seen: BTreeSet<(Kind, String, User)> = BTreeSet::new();
    m.clone().names_mut(&mut |holder, slot, kind, name| {
        // What a parameter says of a type is that type's, below.
        let of_a_type = *kind == Kind::Picture && matches!(holder, Holder::Entry(Kind::Parameter, _));
        if !name.is_empty() && !of_a_type && wanted(kind, name) {
            let who = User::of(holder, slot);
            if seen.insert((kind.clone(), name.clone(), who.clone())) {
                out.entry((kind.clone(), name.clone())).or_default().push(who);
            }
        }
    });
    // A picture a type has through a project parameter is used by that type; by the parameter, where no type has that GUID.
    for (parameter, p) in m.parameters.iter() {
        for (g, v) in &p.type_values {
            let Some(id) = crate::photos::id_of(v).filter(|id| wanted(&Kind::Picture, id)) else { continue };
            let who = match m.library.by_guid(*g) {
                Some((_, entry)) => User::Type {
                    category: crate::parameters::category_of_type(m, &entry.kind, &entry.name).unwrap_or_default(),
                    name: entry.name.clone(),
                    what: parameter.clone(),
                },
                None => User::Entry { kind: Kind::Parameter, name: parameter.clone() },
            };
            if seen.insert((Kind::Picture, id.to_string(), who.clone())) {
                out.entry((Kind::Picture, id.to_string())).or_default().push(who);
            }
        }
    }
    out
}

/// Why the entry `name` of `kind` can't go: what uses it, by name, up to three of them. None where nothing does.
pub fn in_use(m: &Model, kind: &Kind, name: &str) -> Option<String> {
    let users = users_of_entry(m, kind, name);
    (!users.is_empty()).then(|| told(m, &users))
}

/// `users` in a message: the first three, and how many more.
fn told(m: &Model, users: &[User]) -> String {
    let more = if users.len() > 3 { format!(" and {} more", users.len() - 3) } else { String::new() };
    format!("{}{more}", users.iter().take(3).map(|u| describe(u, m)).collect::<Vec<_>>().join(", "))
}

/// Whether the Asset Manager lists entries of `kind`.
fn library_kind_listed(kind: &Kind) -> bool {
    matches!(kind, Kind::Type(_) | Kind::Family) || KINDS.iter().any(|k| library_kind(k).as_ref() == Some(kind))
}

/// The names of the project's assets of one of [`KINDS`], in order.
pub fn names(m: &Model, kind: &str) -> Vec<String> {
    match kind {
        "materials" => m.materials.keys().cloned().collect(),
        "fill_types" => m.region_types.keys().cloned().collect(),
        "fill_patterns" => m.fill_patterns.keys().cloned().collect(),
        "line_patterns" => m.line_patterns.keys().cloned().collect(),
        "line_styles" => m.line_styles.keys().cloned().collect(),
        "pictures" => m.images.keys().cloned().collect(),
        _ => Vec::new(),
    }
}

/// The list for each kind `kind` names, or for every kind: `{materials: [row, …], …}`, a row `{name, id, guid, uses,
/// used_by}`, a picture's `size` (px) and `label`, the name it came in with, and a material's `density`, `mass_per_m2`, `grade`
/// and `parameters` when set. Of [`LISTED`], a row says its `category` too, and a family's its `types`.
pub fn list(m: &Model, kind: Option<&str>) -> Value {
    list_with(m, kind, false)
}

/// [`list`], omitting the `used_by` array on each row when `brief` is true (keeping `uses` and asset metadata).
pub fn list_with(m: &Model, kind: Option<&str>, brief: bool) -> Value {
    let users = users(m);
    let mut out = serde_json::Map::new();
    for k in KINDS.iter().filter(|k| kind.is_none_or(|want| want == **k)) {
        let Some(lk) = library_kind(k) else { continue };
        let rows: Vec<Value> = names(m, k)
            .into_iter()
            .map(|name| {
                let mut row = if brief {
                    let uses = users.get(&(lk.clone(), name.clone())).map_or(0, Vec::len);
                    json!({
                        "name": name,
                        "id": m.library.id(&lk, &name),
                        "guid": m.library.guid(&lk, &name),
                        "uses": uses,
                    })
                } else {
                    let by: Vec<Value> = users.get(&(lk.clone(), name.clone())).into_iter().flatten().map(|u| u.json(m)).collect();
                    json!({
                        "name": name,
                        "id": m.library.id(&lk, &name),
                        "guid": m.library.guid(&lk, &name),
                        "uses": by.len(),
                        "used_by": by,
                    })
                };
                if *k == "materials"
                    && let Some(mat) = m.materials.get(&name)
                {
                    if mat.density.is_finite() && mat.density > 0.0 {
                        row["density"] = json!(mat.density);
                    }
                    if mat.mass_per_m2.is_finite() && mat.mass_per_m2 > 0.0 {
                        row["mass_per_m2"] = json!(mat.mass_per_m2);
                    }
                    if let Some(grade) = &mat.grade {
                        row["grade"] = json!(grade);
                    }
                    if !mat.parameters.is_empty() {
                        row["parameters"] = json!(&mat.parameters);
                    }
                }
                if *k == "pictures"
                    && let Some(p) = m.images.get(&name)
                {
                    let (w, h) = p.size();
                    row["size"] = json!([w, h]);
                    row["label"] = json!(p.name());
                }
                row
            })
            .collect();
        out.insert((*k).to_string(), Value::Array(rows));
    }
    let wants = |k: &str| kind.is_none_or(|want| want == k);
    let row = |lk: &Kind, name: &str, category: &str| {
        let by = users.get(&(lk.clone(), name.to_string())).map_or(&[][..], Vec::as_slice);
        let (id, guid) = (m.library.id(lk, name), m.library.guid(lk, name));
        let mut row = json!({"name": name, "category": category, "id": id, "guid": guid, "uses": by.len()});
        if !brief {
            row["used_by"] = by.iter().map(|u| u.json(m)).collect();
        }
        row
    };
    if wants("families") {
        let rows = m.families.iter().map(|(name, f)| {
            let mut row = row(&Kind::Family, name, &crate::family::category_name(f.category));
            row["types"] = json!(f.types.keys().collect::<Vec<_>>());
            row
        });
        out.insert("families".into(), rows.collect());
    }
    if wants("types") {
        let mut types: Vec<(&str, &Entry)> =
            m.library.entries().filter_map(|(_, e)| if let Kind::Type(c) = &e.kind { Some((c.as_str(), e)) } else { None }).collect();
        types.sort_by_key(|(category, e)| (*category, &e.name));
        out.insert("types".into(), types.into_iter().map(|(category, e)| row(&e.kind, &e.name, category)).collect());
    }
    Value::Object(out)
}

/// What `delete_assets` takes away, by kind and name: each refused while something uses it, saying what.
pub fn delete(m: &mut Model, chosen: &[(String, String)]) -> Result<Vec<(String, String)>, String> {
    let users = users(m);
    for (kind, name) in chosen {
        let Some(lk) = library_kind(kind) else { return Err(format!("`{kind}` is {KIND_NAMES}")) };
        if !names(m, kind).contains(name) {
            return Err(format!("the project has no {} named `{name}`", lk.label()));
        }
        // What else of the chosen uses it goes with it, so a material and its own picture are taken together.
        let by: Vec<User> = users
            .get(&(lk.clone(), name.clone()))
            .into_iter()
            .flatten()
            .filter(|u| !chosen.iter().any(|(k, n)| user_is(u, k, n)))
            .cloned()
            .collect();
        if !by.is_empty() {
            return Err(format!("{} `{name}` is used by {}: take it off them first", lk.label(), told(m, &by)));
        }
    }
    for (kind, name) in chosen {
        match kind.as_str() {
            "materials" => {
                m.materials.remove(name);
            }
            "fill_types" => {
                m.region_types.remove(name);
            }
            "fill_patterns" => {
                m.fill_patterns.remove(name);
            }
            "line_patterns" => {
                m.line_patterns.remove(name);
            }
            "line_styles" => {
                m.line_styles.remove(name);
            }
            _ => {
                m.images.remove(name);
                m.pdfs.remove(name);
            }
        }
    }
    m.sync_library();
    Ok(chosen.to_vec())
}

/// Whether `u` is asset `name` of `kind`.
fn user_is(u: &User, kind: &str, name: &str) -> bool {
    match u {
        User::Material(n) => kind == "materials" && n == name,
        User::FillType(n) => kind == "fill_types" && n == name,
        User::LineStyle(n) => kind == "line_styles" && n == name,
        _ => false,
    }
}

/// How a use reads in a message: `wall 100234`, `wall type Generic 200`, `material Oak`.
pub(crate) fn describe(u: &User, m: &Model) -> String {
    match u {
        User::Element(id) => format!("{} {id}", m.elements.get(*id).map_or("element", |e| e.category())),
        User::Type { category, name, .. } => format!("{category} type {name}"),
        User::Family(n) => format!("family {n}"),
        User::Material(n) => format!("material {n}"),
        User::FillType(n) => format!("fill type {n}"),
        User::LineStyle(n) => format!("line style {n}"),
        User::GridType(n) => format!("grid type {n}"),
        User::ObjectStyle(c) => format!("object style {c}"),
        User::ViewTemplate(n) => format!("view template {n}"),
        User::ScheduleStyle(n) => format!("schedule style {n}"),
        User::Group(n) => format!("group {n}"),
        User::PhaseOverride(n) => format!("phase override {n}"),
        User::Entry { kind, name } => format!("{} {name}", kind.label()),
        User::Project(setting) => format!("the project's {setting}"),
    }
}
