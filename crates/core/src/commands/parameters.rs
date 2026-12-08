//! The parameter commands: import, export, dictionary, batch, list, purge, merge, transfer, type parameters and
//! dictionary mounts.

use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

use crate::categories::category;
use crate::commands::{bad, flag, only, parameter, string};
use crate::engine::Session;
use crate::family;
use crate::library::{Entry, Kind as LibKind};
use crate::model::{Element, Guid, Model, PARAMETER_CATEGORIES, ProjectParameter, Scope};
use crate::parameters::table;
use crate::parameters::*;

type R = Result<Value, String>;

pub(crate) fn import(s: &mut Session, p: &Value) -> R {
    let c = "parameter_import";
    only(c, p, &["path", "names", "map", "resolve", "scopes", "categories", "replace_categories", "skip_conflicts", "dry_run"])?;
    let path = string(c, p, "path")?.ok_or_else(|| bad(c, "`path` is required"))?;
    let mut read = table::read_file(&path).map_err(|e| bad(c, e))?;
    // A project holds no more parameters than this, so no row past so many can make or change one; planning them would only
    // spend the window's time naming each against all the others.
    if read.definitions.len() > crate::model::MAX_PROJECT_PARAMETERS {
        read.definitions.truncate(crate::model::MAX_PROJECT_PARAMETERS);
        read.leave_out(format!("rows past the {} parameters a project holds", crate::model::MAX_PROJECT_PARAMETERS));
    }
    let mut choices = Choices { replace_categories: flag(c, p, "replace_categories")?, ..Choices::default() };
    if let Some(v) = p.get("map").filter(|v| !v.is_null()) {
        choices.map =
            serde_json::from_value(v.clone()).map_err(|_| bad(c, "`map` gives each of the file's categories one of ours, or null"))?;
        if let Some(bad_one) = choices.map.values().flatten().find(|o| !PARAMETER_CATEGORIES.contains(&category(o).as_str())) {
            return Err(bad(c, format!("`{bad_one}` isn't a category it can be for; there are {}", PARAMETER_CATEGORIES.join(", "))));
        }
    }
    if let Some(v) = p.get("resolve").filter(|v| !v.is_null()) {
        choices.resolve = serde_json::from_value(v.clone()).map_err(|_| bad(c, "`resolve` gives a name `same`, `separate` or `skip`"))?;
        if let Some((n, what)) = choices.resolve.iter().find(|(_, w)| !matches!(w.as_str(), "same" | "separate" | "skip")) {
            return Err(bad(c, format!("`{n}`: `{what}` isn't `same`, `separate` or `skip`")));
        }
    }
    if let Some(v) = p.get("scopes").filter(|v| !v.is_null()) {
        choices.scopes = serde_json::from_value(v.clone()).map_err(|_| bad(c, "`scopes` gives a name `instance` or `type`"))?;
    }
    if let Some(v) = p.get("categories").filter(|v| !v.is_null()) {
        choices.categories = serde_json::from_value(v.clone()).map_err(|_| bad(c, "`categories` is a list of categories"))?;
        if let Some(k) = choices.categories.iter().find(|k| !PARAMETER_CATEGORIES.contains(&category(k).as_str())) {
            return Err(bad(c, format!("`{k}` isn't a category it can be for; there are {}", PARAMETER_CATEGORIES.join(", "))));
        }
    }
    if let Some(v) = p.get("names").filter(|v| !v.is_null()) {
        choices.names = Some(serde_json::from_value(v.clone()).map_err(|_| bad(c, "`names` is a list of the file's names"))?);
    }
    let dry_run = flag(c, p, "dry_run")?;
    let mut rows = plan(&s.model, &read.definitions, &choices);
    if dry_run {
        return Ok(report(&rows, &read, true));
    }
    let conflicts: Vec<&Planned> = rows.iter().filter(|r| r.status == "conflict").collect();
    if !conflicts.is_empty() && !flag(c, p, "skip_conflicts")? {
        let named: Vec<String> = conflicts.iter().take(NAMED).map(|r| format!("`{}`: {}", r.name, r.notes.join("; "))).collect();
        return Err(bad(c, format!("{} rows need a decision: {}", conflicts.len(), named.join(" | "))));
    }
    rows.retain(|r| r.status != "conflict");
    apply(s, &rows, read.dictionary.as_ref(), &path)?;
    // The mapping stays with the project, for the next file.
    if !choices.map.is_empty() {
        let m = s.model_mut();
        for (raw, ours) in &choices.map {
            m.parameter_map.insert(raw.clone(), ours.as_ref().map(|o| category(o)));
        }
    }
    Ok(report(&rows, &read, false))
}

/// `rows` done to the session's model.
pub(crate) fn apply(s: &mut Session, rows: &[Planned], dictionary: Option<&table::Source>, path: &str) -> Result<(), String> {
    let c = "parameter_import";
    let dict_name = dictionary.map(|d| d.name.clone());
    if let Some(d) = dictionary {
        // The same dictionary at a new path (its GUID the library's) is followed there; another of that name from another file
        // is another dictionary, whose parameters would otherwise follow this one.
        let same = d.guid.is_some() && s.model.library.guid(&LibKind::Dictionary, &d.name) == d.guid;
        if let Some(other) = s.model.dictionaries.get(&d.name).filter(|o| !same && !o.path.is_empty() && o.path != path) {
            return Err(bad(
                c,
                format!("the project has a dictionary `{}` from {} already; rename one of the two first", d.name, other.path),
            ));
        }
        let m = s.model_mut();
        m.dictionaries.insert(d.name.clone(), DictionaryRef { path: path.to_string(), version: d.version.clone(), revision: d.revision });
        // Its GUID, when the file has one, is what the library knows it by.
        if let Some(g) = d.guid
            && m.library.id(&LibKind::Dictionary, &d.name).is_none()
            && m.library.by_guid(g).is_none()
            && !m.elements.contains_key(g)
        {
            let id = m.fresh_library_id();
            m.library.insert(id, Entry { kind: LibKind::Dictionary, name: d.name.clone(), guid: g })?;
        }
    }
    for r in rows {
        match r.status {
            "create" => {
                let m = s.model_mut();
                if m.parameters.len() >= crate::model::MAX_PROJECT_PARAMETERS {
                    return Err(bad(c, format!("a project holds up to {} parameters", crate::model::MAX_PROJECT_PARAMETERS)));
                }
                let d = &r.definition;
                m.parameters.insert(
                    r.here.clone(),
                    ProjectParameter {
                        kind: d.kind,
                        categories: r.categories.clone(),
                        description: clip(&d.description),
                        group: family::Under::read(&clip(&d.group)),
                        read_only: d.read_only.unwrap_or(false),
                        scope: r.scope,
                        vary_by_group: d.vary_by_group.unwrap_or(false),
                        dictionary: dict_name.clone(),
                        ..ProjectParameter::default()
                    },
                );
                if let Some(g) = d.guid
                    && m.library.by_guid(g).is_none()
                    && !m.elements.contains_key(g)
                    && m.library.id(&LibKind::Parameter, &r.here).is_none()
                {
                    let id = m.fresh_library_id();
                    m.library.insert(id, Entry { kind: LibKind::Parameter, name: r.here.clone(), guid: g })?;
                }
            }
            "modify" => {
                let Some(old) = r.existing.clone() else { continue };
                let d = &r.definition;
                let mut edit = json!({"name": old, "kind": d.kind, "categories": r.categories, "scope": r.scope});
                if r.here != old {
                    edit["rename"] = json!(r.here);
                }
                if let Some(v) = d.vary_by_group {
                    edit["vary_by_group"] = json!(v);
                }
                parameter(s, &edit).map_err(|e| bad(c, e))?;
                let m = s.model_mut();
                if let Some(q) = m.parameters.get_mut(&r.here) {
                    if !d.description.is_empty() {
                        q.description = clip(&d.description);
                    }
                    if !d.group.is_empty() {
                        q.group = family::Under::read(&clip(&d.group));
                    }
                    if let Some(r) = d.read_only {
                        q.read_only = r;
                    }
                    if dict_name.is_some() {
                        q.dictionary = dict_name.clone();
                    }
                    if let Some(g) = r.same_as
                        && !q.same_as.contains(&g)
                    {
                        q.same_as.push(g);
                    }
                }
            }
            _ => {
                // Nothing to change but where it comes from, and who else it is.
                let Some(old) = r.existing.as_ref() else { continue };
                if dict_name.is_some() || r.same_as.is_some() {
                    let m = s.model_mut();
                    if let Some(q) = m.parameters.get_mut(old) {
                        if dict_name.is_some() {
                            q.dictionary = dict_name.clone();
                        }
                        if let Some(g) = r.same_as
                            && !q.same_as.contains(&g)
                        {
                            q.same_as.push(g);
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

pub(crate) fn export(s: &mut Session, p: &Value) -> R {
    let c = "parameter_export";
    only(c, p, &["path", "names", "definitions", "name", "version"])?;
    let path = string(c, p, "path")?.ok_or_else(|| bad(c, "`path` is required"))?;
    let mut m = (*s.model).clone();
    m.sync_library();
    let defs = match p.get("definitions").filter(|v| !v.is_null()) {
        Some(v) => serde_json::from_value(v.clone()).map_err(|e| bad(c, format!("`definitions`: {e}")))?,
        None => chosen(c, &m, p)?,
    };
    let lower = path.to_lowercase();
    let bytes = if lower.ends_with(".txt") {
        return Err(bad(c, "BIMCraft reads Revit's shared parameter files and doesn't write them; export .xlsx, .csv or .bimparams"));
    } else if lower.ends_with(".xlsx") {
        table::to_xlsx(&defs)
    } else if lower.ends_with(".csv") {
        table::to_csv(&defs).into_bytes()
    } else if lower.ends_with(&format!(".{DICTIONARY_EXTENSION}")) {
        let name = string(c, p, "name")?.unwrap_or_else(|| table::stem(&path));
        let version = string(c, p, "version")?.unwrap_or_default();
        let d = Dictionary {
            format: DICTIONARY_FORMAT,
            guid: Some(Guid::new()),
            name,
            version,
            revision: 1,
            changed: today(),
            parameters: defs.clone(),
        };
        serde_json::to_vec_pretty(&d).map_err(|e| bad(c, e))?
    } else {
        return Err(bad(c, "a path ending .xlsx, .csv or .bimparams"));
    };
    std::fs::write(&path, bytes).map_err(|e| bad(c, format!("{path}: {e}")))?;
    Ok(json!({"path": path, "parameters": defs.len()}))
}

/// The `dictionary` command: makes or changes a dictionary's file. The project isn't touched.
pub(crate) fn dictionary(s: &mut Session, p: &Value) -> R {
    let c = "dictionary";
    only(c, p, &["path", "name", "version", "add", "names", "remove", "merge", "skip_conflicts"])?;
    let path = string(c, p, "path")?.ok_or_else(|| bad(c, "`path` is required"))?;
    if !path.to_lowercase().ends_with(&format!(".{DICTIONARY_EXTENSION}")) {
        return Err(bad(c, format!("a dictionary's path ends .{DICTIONARY_EXTENSION}")));
    }
    let fresh = !std::path::Path::new(&path).exists();
    let mut d = if !fresh {
        table::read_dictionary_file(&path).map_err(|e| bad(c, e))?
    } else {
        Dictionary { format: DICTIONARY_FORMAT, guid: Some(Guid::new()), name: table::stem(&path), ..Dictionary::default() }
    };
    let was = d.clone();
    if let Some(n) = string(c, p, "name")? {
        d.name = clip(&n);
    }
    if let Some(v) = string(c, p, "version")? {
        d.version = clip(&v);
    }
    let mut conflicts = Vec::new();
    let put = |d: &mut Dictionary, def: Definition, conflicts: &mut Vec<String>| {
        let at = def.guid.and_then(|g| d.parameters.iter().position(|q| q.guid == Some(g)));
        if let Some(i) = at {
            if let Some(q) = d.parameters.get_mut(i) {
                *q = def;
            }
        } else if d.parameters.iter().any(|q| q.name == def.name) {
            conflicts.push(def.name);
        } else {
            let mut def = def;
            def.guid = def.guid.or_else(|| Some(Guid::new()));
            d.parameters.push(def);
        }
    };
    // Whole files first.
    if let Some(v) = p.get("merge").filter(|v| !v.is_null()) {
        let files: Vec<String> = serde_json::from_value(v.clone()).map_err(|_| bad(c, "`merge` is a list of paths"))?;
        for f in files {
            let read = table::read_file(&f).map_err(|e| bad(c, e))?;
            for def in read.definitions {
                put(&mut d, def, &mut conflicts);
            }
        }
    }
    if p.get("names").is_some_and(|v| !v.is_null()) {
        let mut m = (*s.model).clone();
        m.sync_library();
        for def in chosen(c, &m, p)? {
            put(&mut d, def, &mut conflicts);
        }
    }
    if let Some(v) = p.get("add").filter(|v| !v.is_null()) {
        let list: Vec<Definition> = serde_json::from_value(v.clone()).map_err(|e| bad(c, format!("`add`: {e}")))?;
        for def in list {
            if crate::import::parameter_name(&def.name).as_deref() != Some(def.name.as_str()) {
                return Err(bad(c, format!("`{}`: a name starts with a letter and holds letters, digits, `_` and spaces", def.name)));
            }
            put(&mut d, def, &mut conflicts);
        }
    }
    if let Some(v) = p.get("remove").filter(|v| !v.is_null()) {
        let list: Vec<String> = serde_json::from_value(v.clone()).map_err(|_| bad(c, "`remove` is a list of names or GUIDs"))?;
        d.parameters.retain(|q| !list.contains(&q.name) && !q.guid.is_some_and(|g| list.contains(&g.to_string())));
    }
    if !conflicts.is_empty() && !flag(c, p, "skip_conflicts")? {
        conflicts.truncate(NAMED);
        return Err(bad(c, format!("the dictionary has another parameter of each of these names: {}", conflicts.join(", "))));
    }
    if d.parameters.len() > table::MAX_ROWS {
        return Err(bad(c, format!("a dictionary holds up to {} parameters", table::MAX_ROWS)));
    }
    d.parameters.sort_by(|a, b| a.name.cmp(&b.name));
    if let Some(w) = d.parameters.windows(2).find(|w| w[0].name == w[1].name) {
        return Err(bad(c, format!("two definitions would be called `{}`", w[0].name)));
    }
    // Only a change counts.
    let mut before = was;
    before.parameters.sort_by(|a, b| a.name.cmp(&b.name));
    if fresh || d != before {
        d.revision += 1;
        d.changed = today();
    }
    if fresh || d != before {
        let text = serde_json::to_vec_pretty(&d).map_err(|e| bad(c, e))?;
        std::fs::write(&path, text).map_err(|e| bad(c, format!("{path}: {e}")))?;
    }
    Ok(
        json!({"path": path, "name": d.name, "version": d.version, "revision": d.revision, "changed": d.changed, "guid": d.guid, "parameters": d.parameters}),
    )
}

/// The `parameter_batch` command: several changes at once, all or none.
pub(crate) fn batch(s: &mut Session, p: &Value) -> R {
    let c = "parameter_batch";
    only(c, p, &["ops", "dry_run"])?;
    let ops = p.get("ops").and_then(Value::as_array).ok_or_else(|| bad(c, "`ops` is a list of changes"))?;
    if ops.len() > MAX_OPS {
        return Err(bad(c, format!("up to {MAX_OPS} changes at once")));
    }
    let dry_run = flag(c, p, "dry_run")?;
    let before = std::sync::Arc::clone(&s.model);
    let mut done = Vec::new();
    for (i, op) in ops.iter().enumerate() {
        let what = op.get("op").and_then(Value::as_str).unwrap_or("set");
        let mut body = op.clone();
        if let Some(o) = body.as_object_mut() {
            o.remove("op");
        }
        let at = |e: String| bad(c, format!("change {}: {e}", i + 1));
        match what {
            "set" => {
                parameter(s, &body).map_err(at)?;
                done.push(json!({"op": "set", "name": body.get("rename").or(body.get("name"))}));
            }
            "delete" => {
                let name = body.get("name").and_then(Value::as_str).ok_or_else(|| at("`name` is required".into()))?.to_string();
                parameter(s, &json!({"name": name, "delete": true})).map_err(at)?;
                done.push(json!({"op": "delete", "name": name}));
            }
            "duplicate" => {
                let name = body.get("name").and_then(Value::as_str).ok_or_else(|| at("`name` is required".into()))?.to_string();
                let m = s.model_mut();
                let was = m.parameters.get(&name).cloned().ok_or_else(|| at(format!("there's no parameter `{name}`")))?;
                let base = body.get("as").and_then(Value::as_str).map_or_else(|| format!("{name} Copy"), str::to_string);
                let new = free_name(m, &base, &BTreeSet::new());
                // A duplicate is a parameter of its own: its own GUID (made by the sync), and from no dictionary.
                m.parameters
                    .insert(new.clone(), ProjectParameter { dictionary: None, same_as: Vec::new(), type_values: BTreeMap::new(), ..was });
                done.push(json!({"op": "duplicate", "name": name, "as": new}));
            }
            "rename" => {
                let names: Vec<String> = body
                    .get("names")
                    .cloned()
                    .and_then(|v| serde_json::from_value(v).ok())
                    .ok_or_else(|| at("`names` is a list of parameters".into()))?;
                let text_of = |k: &str| body.get(k).and_then(Value::as_str).unwrap_or("").to_string();
                let (prefix, suffix, find, replace) = (text_of("prefix"), text_of("suffix"), text_of("find"), text_of("replace"));
                for name in names {
                    let mid = if find.is_empty() { name.clone() } else { name.replace(&find, &replace) };
                    let new = format!("{prefix}{mid}{suffix}");
                    if new != name {
                        parameter(s, &json!({"name": name, "rename": new})).map_err(at)?;
                        done.push(json!({"op": "rename", "name": name, "as": new}));
                    }
                }
            }
            other => return Err(at(format!("`{other}` isn't `set`, `delete`, `duplicate` or `rename`"))),
        }
    }
    // The whole result has to hold before anything is said about it.
    let mut m = (*s.model).clone();
    m.sync_library();
    m.check().map_err(|e| bad(c, e))?;
    if dry_run {
        s.model = before;
    }
    Ok(json!({"dry_run": dry_run, "done": done}))
}

/// [`Usage`] of parameter `name`.
pub(crate) fn list(s: &mut Session, p: &Value) -> R {
    only("parameter_list", p, &[])?;
    let mut m = (*s.model).clone();
    m.sync_library();
    let rows: Vec<Value> = m
        .parameters
        .iter()
        .map(|(name, q)| {
            json!({
                "name": name,
                "id": m.library.id(&LibKind::Parameter, name),
                "guid": m.library.guid(&LibKind::Parameter, name),
                "shared": q.dictionary.is_some(),
                "parameter": q,
                "usage": usage(&m, name),
            })
        })
        .collect();
    Ok(json!({"parameters": rows, "dictionaries": m.dictionaries, "map": m.parameter_map}))
}

/// The `parameter_purge` command: takes out the parameters nothing uses.
pub(crate) fn purge(s: &mut Session, p: &Value) -> R {
    let c = "parameter_purge";
    only(c, p, &["dry_run"])?;
    let unused: Vec<String> = s.model.parameters.keys().filter(|n| !usage(&s.model, n).used()).cloned().collect();
    if !flag(c, p, "dry_run")? {
        for n in &unused {
            parameter(s, &json!({"name": n, "delete": true}))?;
        }
    }
    Ok(json!({"purged": unused}))
}

/// The `parameter_merge` command: `from`'s values, and what names it, moved to `into`, and `from` gone; a file holding
/// `from`'s GUID is taken for `into` from then on.
pub(crate) fn merge(s: &mut Session, p: &Value) -> R {
    let c = "parameter_merge";
    only(c, p, &["from", "into", "overwrite"])?;
    let from = string(c, p, "from")?.ok_or_else(|| bad(c, "`from` is required"))?;
    let into = string(c, p, "into")?.ok_or_else(|| bad(c, "`into` is required"))?;
    if from == into {
        return Err(bad(c, "`from` and `into` are the same parameter"));
    }
    let overwrite = flag(c, p, "overwrite")?;
    let mut model = (*s.model).clone();
    model.sync_library();
    let a = model.parameters.get(&from).cloned().ok_or_else(|| bad(c, format!("there's no parameter `{from}`")))?;
    let b = model.parameters.get(&into).cloned().ok_or_else(|| bad(c, format!("there's no parameter `{into}`")))?;
    if a.kind != b.kind {
        return Err(bad(c, format!("`{from}` holds {} and `{into}` holds {}", kind_word(a.kind), kind_word(b.kind))));
    }
    if a.scope != b.scope {
        return Err(bad(
            c,
            format!("one of `{from}` and `{into}` is a type parameter and the other an instance one; make them the same first"),
        ));
    }
    if let Some((g, _)) = a.type_values.iter().find(|(g, v)| !overwrite && b.type_values.get(*g).is_some_and(|w| w != *v)) {
        let ty = model.library.by_guid(*g).map_or_else(|| g.to_string(), |(_, e)| e.name.clone());
        return Err(bad(c, format!("type `{ty}` holds both, with different values; `overwrite` takes `{from}`'s, or change it first")));
    }
    let guid = model.library.guid(&LibKind::Parameter, &from);
    // Values that differ stop it, unless told.
    let mut differ = 0;
    for e in model.elements.values() {
        if holds_value(&model, e, &from)
            && holds_value(&model, e, &into)
            && let Some(ps) = e.params()
            && ps.get(&from) != ps.get(&into)
        {
            differ += 1;
        }
    }
    differ += model
        .materials
        .values()
        .filter(|x| matches!((x.parameters.get(&from), x.parameters.get(&into)), (Some(a), Some(b)) if a != b))
        .count();
    if differ > 0 && !overwrite {
        return Err(bad(
            c,
            format!("{differ} elements hold both, with different values; `overwrite` takes `{from}`'s, or change them first"),
        ));
    }
    let families = model.families.clone();
    let m = s.model_mut();
    let mut moved = 0;
    for e in m.elements.values_mut() {
        let theirs = e.family().and_then(|(f, _)| families.get(f)).is_some_and(|f| f.parameters.iter().any(|q| q.name == from));
        match e {
            Element::Schedule(sc) => {
                for f in &mut sc.fields {
                    match &mut f.formula {
                        Some(text) => *text = rename_in_formula(text, &from, &into),
                        None if f.name == from => f.name = into.clone(),
                        None => {}
                    }
                }
                let mut seen = BTreeSet::new();
                sc.fields.retain(|f| f.formula.is_some() || seen.insert(f.name.clone()));
                sc.filters.iter_mut().filter(|f| f.field == from).for_each(|f| f.field = into.clone());
                sc.sort.iter_mut().filter(|x| x.field == from).for_each(|x| x.field = into.clone());
            }
            Element::Tag(t) if t.label.as_deref() == Some(from.as_str()) => t.label = Some(into.clone()),
            _ => {}
        }
        if !theirs
            && let Some(ps) = e.params_mut()
            && let Some(v) = ps.remove(&from)
        {
            if overwrite || !ps.contains_key(&into) {
                ps.insert(into.clone(), v);
            }
            moved += 1;
        }
    }
    for x in m.materials.values_mut() {
        if let Some(v) = x.parameters.remove(&from) {
            if overwrite || !x.parameters.contains_key(&into) {
                x.parameters.insert(into.clone(), v);
            }
            moved += 1;
        }
    }
    for f in m.view_filters.values_mut() {
        f.rules.iter_mut().filter(|r| r.field == from).for_each(|r| r.field = into.clone());
    }
    m.parameters.remove(&from);
    if let Some(q) = m.parameters.get_mut(&into) {
        for (g, v) in a.type_values {
            if overwrite {
                q.type_values.insert(g, v);
            } else {
                q.type_values.entry(g).or_insert(v);
            }
        }
        q.categories.extend(a.categories);
        q.categories.sort();
        q.categories.dedup();
        q.same_as.extend(a.same_as);
        q.same_as.extend(guid);
        q.same_as.sort_by_key(ToString::to_string);
        q.same_as.dedup();
    }
    Ok(json!({"into": into, "values": moved, "overwritten": if overwrite { differ } else { 0 }}))
}

/// The `family_parameter_transfer` command: parameters copied from one family to others, with what their formulas read.
pub(crate) fn family_transfer(s: &mut Session, p: &Value) -> R {
    let c = "family_parameter_transfer";
    only(c, p, &["from", "to", "names", "prefix", "suffix", "find", "replace"])?;
    let from = string(c, p, "from")?.ok_or_else(|| bad(c, "`from` is required"))?;
    let to: Vec<String> = p
        .get("to")
        .cloned()
        .and_then(|v| serde_json::from_value(v).ok())
        .filter(|l: &Vec<String>| !l.is_empty())
        .ok_or_else(|| bad(c, "`to` is a list of families"))?;
    let names: Vec<String> = p
        .get("names")
        .cloned()
        .and_then(|v| serde_json::from_value(v).ok())
        .filter(|l: &Vec<String>| !l.is_empty())
        .ok_or_else(|| bad(c, "`names` is a list of its parameters"))?;
    let source = s.model.families.get(&from).cloned().ok_or_else(|| bad(c, format!("there's no family `{from}`")))?;
    if let Some(n) = names.iter().find(|n| !source.parameters.iter().any(|q| q.name == **n)) {
        return Err(bad(c, format!("`{from}` has no parameter `{n}`")));
    }
    if let Some(f) = to.iter().find(|f| !s.model.families.contains_key(*f)) {
        return Err(bad(c, format!("there's no family `{f}`")));
    }
    // What's asked, and what its formulas read.
    let mut take: Vec<String> = names.clone();
    let mut i = 0;
    while let Some(n) = take.get(i).cloned() {
        i += 1;
        if let Some(text) = source.parameters.iter().find(|q| q.name == n).and_then(|q| q.formula.as_ref()) {
            for q in &source.parameters {
                if !take.contains(&q.name) && formula_names(text, &q.name) {
                    take.push(q.name.clone());
                }
            }
        }
    }
    let (prefix, suffix) = (string(c, p, "prefix")?.unwrap_or_default(), string(c, p, "suffix")?.unwrap_or_default());
    let (find, replace) = (string(c, p, "find")?.unwrap_or_default(), string(c, p, "replace")?.unwrap_or_default());
    let new_name = |n: &str| {
        let mid = if find.is_empty() { n.to_string() } else { n.replace(&find, &replace) };
        format!("{prefix}{mid}{suffix}")
    };
    let mut report = Vec::new();
    let m = s.model_mut();
    for family in &to {
        if *family == from && prefix.is_empty() && suffix.is_empty() && find.is_empty() {
            continue;
        }
        let Some(target) = m.families.get_mut(family) else { continue };
        let (mut added, mut skipped) = (Vec::new(), Vec::new());
        for n in &take {
            let Some(q) = source.parameters.iter().find(|q| q.name == *n) else { continue };
            let name = new_name(n);
            if target.parameters.iter().any(|t| t.name == name) {
                skipped.push(name);
                continue;
            }
            let mut copy = q.clone();
            copy.name = name.clone();
            if let Some(text) = &mut copy.formula {
                for other in &take {
                    *text = rename_in_formula(text, other, &new_name(other));
                }
            }
            target.parameters.push(copy);
            added.push(name);
        }
        report.push(json!({"family": family, "added": added, "skipped": skipped}));
    }
    Ok(json!({"families": report}))
}

/// Today, `YYYY-MM-DD`, in UTC.
pub(crate) fn type_parameter(s: &mut Session, p: &Value) -> R {
    let c = "type_parameter";
    only(c, p, &["category", "family", "type", "values", "copy_to"])?;
    let name = string(c, p, "type")?.ok_or_else(|| bad(c, "`type` is required"))?;
    let values = p.get("values").filter(|v| !v.is_null());
    let copy_to = string(c, p, "copy_to")?;
    let mut synced = (*s.model).clone();
    synced.sync_library();
    let (kind, entry, guid) = named_type(c, &synced, p, &name)?;
    let cat = category_of_type(&synced, &kind, &entry).unwrap_or_default();
    let held = |m: &Model, g: Guid| -> BTreeMap<String, Value> {
        m.parameters.iter().filter_map(|(n, q)| Some((n.clone(), q.type_values.get(&g)?.clone()))).collect()
    };
    if values.is_none() && copy_to.is_none() {
        return Ok(json!({"type": entry, "values": held(&synced, guid)}));
    }
    let mut set: Vec<(String, Guid, Value)> = Vec::new();
    if let Some(v) = values {
        let map = v.as_object().ok_or_else(|| bad(c, "`values` gives each parameter a value, or null"))?;
        for (n, value) in map {
            let q = synced.parameters.get(n).ok_or_else(|| bad(c, format!("there's no parameter `{n}`")))?;
            if q.scope != Scope::Type {
                return Err(bad(c, format!("`{n}` is an instance parameter: its value is each element's, set with `modify`")));
            }
            if !q.categories.contains(&cat) {
                return Err(bad(c, format!("`{n}` isn't for {cat}s")));
            }
            if !value.is_null() && !q.holds(value) {
                return Err(bad(c, format!("`{n}` holds {}, not {value}", kind_word(q.kind))));
            }
            set.push((n.clone(), guid, value.clone()));
        }
    }
    if let Some(to) = &copy_to {
        let (_, _, there) = named_type(c, &synced, p, to)?;
        for (n, v) in held(&synced, guid) {
            set.push((n, there, v));
        }
    }
    *s.model_mut() = synced;
    let m = s.model_mut();
    for (n, g, v) in set {
        if let Some(q) = m.parameters.get_mut(&n) {
            if v.is_null() {
                q.type_values.remove(&g);
            } else {
                q.type_values.insert(g, v);
            }
        }
    }
    Ok(json!({"type": entry, "values": held(m, guid)}))
}

/// A parameter a family is to have, as `family_parameter_add` takes it.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct NewFamilyParameter {
    name: String,
    #[serde(default)]
    kind: family::Kind,
    #[serde(default)]
    instance: bool,
    #[serde(default)]
    value: Value,
    #[serde(default)]
    formula: Option<String>,
    #[serde(default)]
    group: String,
    #[serde(default)]
    definition: Option<Guid>,
}

/// The `family_parameter_add` command: new parameters for several families at once. All or none: [`Model::check`] goes over each
/// family after, and the engine takes the lot back when one can't hold them.
pub(crate) fn family_add(s: &mut Session, p: &Value) -> R {
    let c = "family_parameter_add";
    only(c, p, &["families", "parameters"])?;
    let families: Vec<String> = p
        .get("families")
        .cloned()
        .and_then(|v| serde_json::from_value(v).ok())
        .filter(|l: &Vec<String>| !l.is_empty())
        .ok_or_else(|| bad(c, "`families` is a list of families"))?;
    let new: Vec<NewFamilyParameter> = p
        .get("parameters")
        .cloned()
        .ok_or_else(|| bad(c, "`parameters` is a list of parameters"))
        .and_then(|v| serde_json::from_value(v).map_err(|e| bad(c, format!("`parameters`: {e}"))))?;
    if new.len() > MAX_OPS {
        return Err(bad(c, format!("up to {MAX_OPS} parameters at once")));
    }
    if let Some(f) = families.iter().find(|f| !s.model.families.contains_key(*f)) {
        return Err(bad(c, format!("there's no family `{f}`")));
    }
    for q in &new {
        if !family::nameable(&q.name) {
            return Err(bad(c, format!("`{}`: a name starts with a letter and holds letters, digits, `_` and spaces", q.name)));
        }
    }
    let m = s.model_mut();
    let mut report = Vec::new();
    for name in &families {
        let Some(f) = m.families.get_mut(name) else { continue };
        let (mut added, mut skipped) = (Vec::new(), Vec::new());
        for q in &new {
            if f.parameters.iter().any(|t| t.name == q.name) {
                skipped.push(q.name.clone());
                continue;
            }
            f.parameters.push(family::Parameter {
                name: q.name.clone(),
                kind: q.kind,
                instance: q.instance,
                value: q.value.clone(),
                formula: q.formula.clone().filter(|t| !t.trim().is_empty()),
                group: family::Under::read(&clip(&q.group)),
                shared: q.definition,
                ..family::Parameter::default()
            });
            added.push(q.name.clone());
        }
        report.push(json!({"family": name, "added": added, "skipped": skipped}));
    }
    Ok(json!({"families": report}))
}

/// The `dictionary_mount` command: a dictionary's file kept with the project, or taken off it.
pub(crate) fn dictionary_mount(s: &mut Session, p: &Value) -> R {
    let c = "dictionary_mount";
    only(c, p, &["path", "name", "remove"])?;
    if flag(c, p, "remove")? {
        let name = string(c, p, "name")?.ok_or_else(|| bad(c, "`name` is required"))?;
        if !s.model.dictionaries.contains_key(&name) {
            return Err(bad(c, format!("no dictionary `{name}` is loaded")));
        }
        let using: Vec<&str> = s
            .model
            .parameters
            .iter()
            .filter(|(_, q)| q.dictionary.as_deref() == Some(&name))
            .map(|(n, _)| n.as_str())
            .take(NAMED)
            .collect();
        if !using.is_empty() {
            return Err(bad(c, format!("these come from `{name}`; make them project parameters first: {}", using.join(", "))));
        }
        s.model_mut().dictionaries.remove(&name);
        return Ok(json!({"removed": name}));
    }
    let path = string(c, p, "path")?.ok_or_else(|| bad(c, "`path` is required"))?;
    let d = table::read_dictionary_file(&path).map_err(|e| bad(c, e))?;
    // The same dictionary by its GUID, whatever the file is called now and wherever it is.
    let known = d
        .guid
        .and_then(|g| s.model.library.by_guid(g))
        .filter(|(_, e)| e.kind == LibKind::Dictionary && s.model.dictionaries.contains_key(&e.name))
        .map(|(_, e)| e.name.clone());
    if known.is_none()
        && let Some(r) = s.model.dictionaries.get(&d.name).filter(|r| r.path != path)
    {
        return Err(bad(c, format!("a dictionary `{}` is loaded already, from {}: name this one otherwise", d.name, r.path)));
    }
    let name = known.unwrap_or_else(|| d.name.clone());
    if !s.model.dictionaries.contains_key(&name) && s.model.dictionaries.len() >= MAX_DICTIONARIES {
        return Err(bad(c, format!("a project keeps up to {MAX_DICTIONARIES} dictionaries")));
    }
    let m = s.model_mut();
    let was = m.dictionaries.get(&name).map_or(0, |r| r.revision);
    m.dictionaries.insert(name.clone(), DictionaryRef { path: path.clone(), version: d.version.clone(), revision: was });
    if let Some(g) = d.guid
        && m.library.id(&LibKind::Dictionary, &name).is_none()
        && m.library.by_guid(g).is_none()
        && !m.elements.contains_key(g)
    {
        let id = m.fresh_library_id();
        m.library.insert(id, Entry { kind: LibKind::Dictionary, name: name.clone(), guid: g })?;
    }
    Ok(json!({"name": name, "path": path, "revision": d.revision}))
}

pub(crate) fn named_type(c: &str, m: &Model, p: &Value, name: &str) -> Result<(LibKind, String, Guid), String> {
    let (kind, entry) = match string(c, p, "family")? {
        Some(f) => {
            let fam = m.families.get(&f).ok_or_else(|| bad(c, format!("there's no family `{f}`")))?;
            if !fam.types.contains_key(name) {
                return Err(bad(c, format!("family `{f}` has no type `{name}`")));
            }
            (LibKind::FamilyType, format!("{f}: {name}"))
        }
        None => {
            let cat = string(c, p, "category")?.ok_or_else(|| bad(c, "`category` or `family` is required"))?;
            let cat = category(&cat);
            if !m.type_names(&cat).contains(&name) {
                return Err(bad(c, format!("{cat} has no type `{name}`")));
            }
            (LibKind::Type(cat), name.to_string())
        }
    };
    let guid = m.library.guid(&kind, &entry).ok_or_else(|| bad(c, format!("`{entry}` has no GUID yet")))?;
    Ok((kind, entry, guid))
}
