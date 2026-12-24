//! The starter library: what a new project starts with, for a project that lacks it, and a project file of the user's own read
//! the same way. A tool puts its starter types and families in [`Model::new_in`] and nowhere else, and they are here; it needs
//! no command of its own for a project from before them. [`own`] is that new project, with the starter title blocks made into
//! families; [`list`] says what it holds and what a project has of it; [`add`] brings in what is asked for and what that needs
//! (a type's materials and profile, a material's pictures and patterns), as Insert from File does (`insert.rs`), and nothing
//! else.
//!
//! What a project has, it keeps: nothing here overwrites. What an entry needs is read off [`Model::lib_refs_mut`], the list
//! rename and purge go by, with the entry alone in a bare model: a new kind of type that follows renames is carried whole.

mod picture;
pub mod sheet;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde_json::Value;

use crate::bima::Existing;
use crate::family::{Family, title_block};
use crate::geom::P2;
use crate::ids::Guid;
use crate::insert::{Wanted, copy_definition, insert_entries};
use crate::language::Language;
use crate::library::{Entry, Kind};
use crate::model::Model;

pub use picture::{On, Picture, picture};

/// A library: a model whose families, types and materials are offered. Its elements, if it has any, are not.
#[derive(Clone)]
pub struct Library {
    pub model: Arc<Model>,
    /// BIMCraft's own, whose entries get new GUIDs each time it is made: known by their names alone.
    pub own: bool,
}

/// What a project has of an entry of the library.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Have {
    No,
    /// The same.
    Same,
    /// The family, less some of its types.
    Partly,
    /// The same entry, changed here or in the library since.
    Differs,
    /// Another entry of that name.
    Other,
}

impl Have {
    /// As the command says it.
    pub fn key(self) -> &'static str {
        match self {
            Have::No => "no",
            Have::Same => "same",
            Have::Partly => "partly",
            Have::Differs => "differs",
            Have::Other => "other",
        }
    }
}

/// One thing the library offers: a family, a type of a system family, or a material.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub kind: Kind,
    pub name: String,
    /// What it is listed under: a family's category (`door`, `profile`…), the category a type is of (`wall`, `fascia`…), or
    /// `material`.
    pub category: String,
    pub have: Have,
    /// A family's types, and whether the project has each.
    pub types: Vec<(String, bool)>,
}

/// What [`add`] did, each entry as its kind and its name here.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Added {
    pub added: Vec<(Kind, String)>,
    /// Asked for, and in the project already.
    pub skipped: Vec<(Kind, String)>,
    /// Brought in beside the project's own: its name there, and here.
    pub renamed: Vec<(Kind, String, String)>,
    /// What came along because something brought in needs it.
    pub with: Vec<(Kind, String)>,
    /// What brought-in entries (first, by their names in the library) use of the project's own, by its name here, where it
    /// differs from the library's.
    pub uses: Vec<(String, (Kind, String))>,
    pub left_out: Vec<String>,
}

/// BIMCraft's own library in `language`: a new project, with the plain title block ([`sheet::title_block`]) and the starter
/// title blocks as families of a type for each paper.
pub fn own(language: Language) -> Library {
    let mut m = Model::new_in("", language);
    if let Some(f) = sheet::title_block(language) {
        m.families.insert(language.word(sheet::NAME).to_string(), f);
    }
    for name in crate::title_starters::names() {
        let Some(tb) = crate::title_starters::make(name, language) else { continue };
        let papers: Vec<(String, P2)> =
            tb.sizes.iter().filter_map(|s| crate::model::paper(s).map(|p| (title_block::type_name(s, p), p))).collect();
        if let Ok(f) = title_block::from_old(&m, &tb, &papers, &BTreeMap::new()) {
            m.families.insert(name.to_string(), f);
        }
    }
    m.sync_library();
    Library { model: Arc::new(m), own: true }
}

/// The families, types and materials `library` offers `to`, by category, then name.
pub fn list(library: &Library, to: &Model) -> Vec<Item> {
    let from = &*library.model;
    let bare = bare(from);
    let mut out: Vec<Item> = from
        .library
        .entries()
        .filter_map(|(_, e)| {
            let family = (e.kind == Kind::Family).then(|| from.families.get(&e.name)).flatten();
            let category = match &e.kind {
                Kind::Family => crate::family::category_name(family?.category),
                Kind::Type(c) => c.clone(),
                Kind::Material => "material".to_string(),
                _ => return None,
            };
            let theirs = here(to, from, &e.kind, &e.name).filter(|_| e.kind == Kind::Family).and_then(|n| to.families.get(&n));
            let types = family
                .map_or(Vec::new(), |f| f.types.keys().map(|t| (t.clone(), theirs.is_some_and(|x| x.types.contains_key(t)))).collect());
            Some(Item { have: have(library, &bare, to, &e.kind, &e.name), kind: e.kind.clone(), name: e.name.clone(), category, types })
        })
        .collect();
    out.sort_by(|a, b| (&a.category, &a.name, &a.kind).cmp(&(&b.category, &b.name, &b.kind)));
    out
}

/// What `to` calls `from`'s `kind` `name`, where it has it: by GUID whatever its name, else by name.
fn here(to: &Model, from: &Model, kind: &Kind, name: &str) -> Option<String> {
    let by_guid = from.library.guid(kind, name).and_then(|g| to.library.by_guid(g)).filter(|(_, e)| e.kind == *kind);
    match by_guid {
        Some((_, e)) => Some(e.name.clone()),
        None => to.library.id(kind, name).map(|_| name.to_string()),
    }
}

/// What `to` has of the library's `kind` `name`.
fn have(library: &Library, bare: &Model, to: &Model, kind: &Kind, name: &str) -> Have {
    let from = &*library.model;
    let Some(named) = here(to, from, kind, name) else { return Have::No };
    if let (Kind::Family, Some(a), Some(b)) = (kind, from.families.get(name), to.families.get(&named)) {
        // Told apart by what both have: a family whose spare types were purged is the same one.
        let less = |f: &Family, g: &Family| {
            let mut f = f.clone();
            f.types.retain(|t, _| g.types.contains_key(t));
            f.plants.retain(|t, _| g.types.contains_key(t));
            told(serde_json::to_value(f).ok())
        };
        if less(a, b) == less(b, a) {
            return if a.types.keys().all(|t| b.types.contains_key(t)) { Have::Same } else { Have::Partly };
        }
    } else if told(definition(bare, from, kind, name)) == told(definition(bare, to, kind, &named)) {
        return Have::Same;
    }
    let same_entry = from.library.guid(kind, name).is_some_and(|g| to.library.by_guid(g).is_some());
    if library.own || same_entry { Have::Differs } else { Have::Other }
}

/// Entry `kind` `name` of `m`, as a file writes it, whatever it is called: put alone in `bare`.
fn definition(bare: &Model, m: &Model, kind: &Kind, name: &str) -> Option<Value> {
    if *kind == Kind::Material {
        return serde_json::to_value(m.materials.get(name)?).ok();
    }
    let mut alone = bare.clone();
    if !copy_definition(&mut alone, m, kind, name, "x") {
        return None;
    }
    match kind {
        Kind::Type(_) => serde_json::to_value(&*alone.types).ok(),
        // A pattern, a picture, a line style: with the bare model round it, which is the same both times.
        _ => serde_json::to_value(&alone).ok(),
    }
}

/// What `to` calls entry `kind` `name` of the library that a type needs, where what it has under it differs. A family's type
/// is held against the project's, with the family it is of.
fn differs(library: &Library, bare: &Model, to: &Model, (kind, name): &(Kind, String)) -> Option<String> {
    let from = &*library.model;
    if *kind != Kind::FamilyType {
        let unlike = matches!(have(library, bare, to, kind, name), Have::Differs | Have::Other);
        return if unlike { here(to, from, kind, name) } else { None };
    }
    let (family, a, ty) = from.families.iter().find_map(|(f, a)| {
        let ty = name.strip_prefix(f.as_str())?.strip_prefix(": ")?;
        a.types.contains_key(ty).then_some((f, a, ty))
    })?;
    let named = here(to, from, &Kind::Family, family)?;
    let b = to.families.get(&named).filter(|b| b.types.contains_key(ty))?;
    let alone = |f: &Family| {
        let mut f = f.clone();
        f.types.retain(|t, _| t == ty);
        f.plants.retain(|t, _| t == ty);
        told(serde_json::to_value(f).ok())
    };
    (alone(a) != alone(b)).then(|| format!("{named}: {ty}"))
}

/// `v` without what tells two copies of one thing apart: its parts' ids go, and each GUID is the number of its first place.
fn told(v: Option<Value>) -> Option<Value> {
    fn walk(v: &mut Value, seen: &mut Vec<Guid>) {
        match v {
            Value::String(s) => {
                if let Some(g) = Guid::parse(s).filter(|_| s.contains('-')) {
                    let at = seen.iter().position(|x| *x == g).unwrap_or_else(|| {
                        seen.push(g);
                        seen.len() - 1
                    });
                    *s = format!("#{at}");
                }
            }
            Value::Array(a) => a.iter_mut().for_each(|x| walk(x, seen)),
            Value::Object(o) => {
                if o.get("id").is_some_and(Value::is_u64) {
                    o.remove("id");
                }
                o.values_mut().for_each(|x| walk(x, seen));
            }
            _ => {}
        }
    }
    let mut v = v?;
    walk(&mut v, &mut Vec::new());
    Some(v)
}

/// Whether type rows of family `a` say in family `b` what they say in `a`: the same parameters, of the same kinds.
fn same_parameters(a: &Family, b: &Family) -> bool {
    let set = |f: &Family| f.parameters.iter().map(|p| (p.name.clone(), format!("{:?}", p.kind), p.instance)).collect::<BTreeSet<_>>();
    a.category == b.category && set(a) == set(b)
}

/// Brings `wanted` of the library into `to`, with what they need. What the project has stays: `existing` skips it, or with
/// [`Existing::Rename`] brings the library's in beside it as `name 2` where the two differ. A family the project has less some
/// of its types gets those types. Unchecked: the engine checks the model after the command, and undoes it on an error.
pub fn add(to: &mut Model, library: &Library, wanted: &[(Kind, String)], existing: Existing) -> Result<Added, String> {
    if existing == Existing::Replace {
        return Err("the library never writes over what the project has: `existing` is skip or rename".into());
    }
    let from = &*library.model;
    let bare = bare(from);
    let none = needs(&bare);
    let mut out = Added::default();
    let mut take = Wanted::default();
    // Types the project's own families lack: the family there, the type, and what the family is called here.
    let mut rows: BTreeSet<(String, String, String)> = BTreeSet::new();
    let asked: BTreeSet<&(Kind, String)> = wanted.iter().collect();
    // Families that must come in beside the project's, whose parameters are others.
    let mut forced: BTreeSet<(Kind, String)> = BTreeSet::new();
    // What each entry that comes in needs and the project has otherwise.
    let mut leans: Vec<(String, (Kind, String), String)> = Vec::new();
    let mut todo: Vec<(Kind, String)> = wanted.iter().rev().cloned().collect();
    while let Some(entry) = todo.pop() {
        if !take.entries.insert(entry.clone()) {
            continue;
        }
        let (kind, name) = &entry;
        let is_asked = asked.contains(&entry);
        let has = have(library, &bare, to, kind, name);
        // The entry alone, to read what it needs; of a family the project has, the types it lacks alone.
        let mut alone = bare.clone();
        if !copy_definition(&mut alone, from, kind, name, name) {
            if is_asked {
                out.left_out.push(format!("{} `{name}`: the library can't carry it", kind.label()));
            }
            // Else a built-in pattern, or a name no library holds.
            take.entries.remove(&entry);
            continue;
        }
        let beside = forced.contains(&entry) || is_asked && existing == Existing::Rename && matches!(has, Have::Differs | Have::Other);
        if beside {
            take.beside.insert(entry.clone());
        } else if has != Have::No {
            let named = here(to, from, kind, name).unwrap_or_else(|| name.clone());
            let lacks: Vec<String> = match (kind, from.families.get(name), to.families.get(&named)) {
                (Kind::Family, Some(a), Some(b)) if is_asked && same_parameters(a, b) => {
                    a.types.keys().filter(|t| !b.types.contains_key(*t)).cloned().collect()
                }
                _ => Vec::new(),
            };
            if lacks.is_empty() {
                if is_asked {
                    out.skipped.push((kind.clone(), named));
                }
                continue;
            }
            if let Some(f) = alone.families.get_mut(name) {
                f.types.retain(|t, _| lacks.contains(t));
            }
            for t in lacks {
                out.added.push((Kind::FamilyType, format!("{named}: {t}")));
                rows.insert((name.clone(), t, named.clone()));
            }
        }
        let refs: Vec<(Kind, String)> = needs(&alone)
            .into_iter()
            .filter(|(r, n)| *n > none.get(r).copied().unwrap_or(0))
            .map(|(r, _)| r)
            .filter(|(k, n)| *k != Kind::Material || from.materials.contains_key(n))
            .collect();
        // A type of a family the project has too: that family has the type, or takes it.
        for (_, family) in refs.iter().filter(|(k, _)| *k == Kind::Family) {
            let Some(named) = here(to, from, &Kind::Family, family) else { continue };
            let (Some(a), Some(b)) = (from.families.get(family), to.families.get(&named)) else { continue };
            let prefix = format!("{family}: ");
            let of = (Kind::Family, family.clone());
            if existing == Existing::Rename {
                if !same_parameters(a, b) && forced.insert(of.clone()) {
                    take.entries.remove(&of);
                }
                let differs = || matches!(have(library, &bare, to, &Kind::Family, family), Have::Differs | Have::Other);
                if forced.contains(&of) || asked.contains(&of) && differs() {
                    continue;
                }
            }
            for t in refs.iter().filter(|(k, _)| *k == Kind::FamilyType).filter_map(|(_, n)| n.strip_prefix(&prefix)) {
                if b.types.contains_key(t) && a.category == b.category {
                    continue;
                }
                if !same_parameters(a, b) {
                    return Err(format!(
                        "{} `{name}` needs the family `{family}` with its type `{t}`, and the project has another family of that name; \
                         rename that one first (`rename`)",
                        kind.label()
                    ));
                }
                if rows.insert((family.clone(), t.to_string(), named.clone())) {
                    out.with.push((Kind::FamilyType, format!("{named}: {t}")));
                }
            }
        }
        for r in &refs {
            // A family named with its type is told by the type.
            let typed = r.0 == Kind::Family && refs.iter().any(|(k, n)| *k == Kind::FamilyType && n.starts_with(&format!("{}: ", r.1)));
            if let Some(named) = (!typed).then(|| differs(library, &bare, to, r)).flatten() {
                leans.push((name.clone(), r.clone(), named));
            }
        }
        todo.extend(refs.into_iter().filter(|(k, _)| *k != Kind::FamilyType));
    }
    // But for what comes in beside the project's after all.
    for (name, (kind, used), named) in leans {
        let beside = take.beside.iter().any(|(k, n)| {
            *k == kind && *n == used || *k == Kind::Family && kind == Kind::FamilyType && used.starts_with(&format!("{n}: "))
        });
        let row = (name, (kind, named));
        if !beside && !out.uses.contains(&row) {
            out.uses.push(row);
        }
    }

    let news: Vec<(Kind, String)> =
        take.entries.iter().filter(|e| !take.beside.contains(e) && here(to, from, &e.0, &e.1).is_none()).cloned().collect();
    let (made, renames) = insert_entries(to, from, &take)?;
    out.left_out.extend(made.left_out);
    for e in news {
        if to.library.id(&e.0, &e.1).is_none() {
            continue;
        }
        if asked.contains(&e) { out.added.push(e) } else { out.with.push(e) }
    }
    for (kind, name) in take.beside {
        let named = renames.get(&(kind.clone(), name.clone())).cloned().unwrap_or_else(|| name.clone());
        out.renamed.push((kind, name, named));
    }
    for (family, t, named) in rows {
        let Some(mut f) = from.families.get(&family).cloned() else { continue };
        f.types.retain(|n, _| *n == t);
        f.material_refs_mut(&mut |m| {
            if let Some(n) = renames.get(&(Kind::Material, m.clone())) {
                *m = n.clone();
            }
        });
        let Some(theirs) = to.families.get_mut(&named) else { continue };
        if let Some(plant) = f.plants.remove(&t) {
            theirs.plants.insert(t.clone(), plant);
        }
        if let Some(row) = f.types.remove(&t) {
            theirs.types.insert(t.clone(), row);
        }
        let full = format!("{named}: {t}");
        if let Some(guid) = from.library.guid(&Kind::FamilyType, &format!("{family}: {t}"))
            && to.library.by_guid(guid).is_none()
            && to.library.id(&Kind::FamilyType, &full).is_none()
        {
            let id = to.fresh_library_id();
            to.library.insert(id, Entry { kind: Kind::FamilyType, name: full, guid })?;
        }
    }
    Ok(out)
}

/// What adding one entry does besides, told before it is added.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Brings {
    /// What it needs, and what that needs, less what the project has.
    pub with: BTreeSet<(Kind, String)>,
    /// What it uses of the project's own, by its name there, where it differs from the library's.
    pub uses: BTreeSet<(Kind, String)>,
}

/// What [`add`] would do besides for the library's `kind` `name` alone.
pub fn brings(library: &Library, to: &Model, kind: &Kind, name: &str) -> Brings {
    let from = &*library.model;
    let bare = bare(from);
    let none = needs(&bare);
    let mut out = Brings::default();
    let mut seen: BTreeSet<(Kind, String)> = BTreeSet::new();
    let mut todo = vec![(kind.clone(), name.to_string())];
    while let Some(entry) = todo.pop() {
        let mut alone = bare.clone();
        // A built-in pattern, or a name no library holds, comes with nothing.
        if !seen.insert(entry.clone()) || !copy_definition(&mut alone, from, &entry.0, &entry.1, &entry.1) {
            continue;
        }
        if seen.len() > 1 {
            out.with.insert(entry);
        }
        let refs: Vec<(Kind, String)> =
            needs(&alone).into_iter().filter(|(r, n)| *n > none.get(r).copied().unwrap_or(0)).map(|(r, _)| r).collect();
        for r in &refs {
            // A family named with its type is told by the type.
            let typed = r.0 == Kind::Family && refs.iter().any(|(k, n)| *k == Kind::FamilyType && n.starts_with(&format!("{}: ", r.1)));
            if let Some(named) = (!typed).then(|| differs(library, &bare, to, r)).flatten() {
                out.uses.insert((r.0.clone(), named));
            }
        }
        todo.extend(refs.into_iter().filter(|(k, n)| *k != Kind::FamilyType && here(to, from, k, n).is_none()));
    }
    out
}

/// A model to hold one entry at a time: `like`'s language, with none of the kinds [`add`] brings.
fn bare(like: &Model) -> Model {
    let mut m = Model::new_in("", like.language);
    m.elements = crate::ids::Elements::new();
    m.types = crate::model::Types::default().into();
    m.families = BTreeMap::new().into();
    m.materials = BTreeMap::new().into();
    m.images.clear();
    m.view_templates.clear();
    m.view_filters.clear();
    m.fill_patterns.clear();
    m.region_types.clear();
    m.line_patterns.clear();
    m.line_styles.clear();
    m.grid_types.clear();
    m.library = crate::library::Library::default();
    m
}

/// The library entries `m` names, and how often.
fn needs(m: &Model) -> BTreeMap<(Kind, String), usize> {
    let mut out = BTreeMap::new();
    m.clone().lib_refs_mut(&mut |kind, name| *out.entry((kind.clone(), name.clone())).or_default() += 1);
    out
}
