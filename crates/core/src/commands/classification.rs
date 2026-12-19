//! The classification commands: systems, table loading, parameters, classify, and the AI brief's brief/answer/check.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use crate::classification::*;
use crate::commands::{bad, flag, only, string};
use crate::engine::Session;
use crate::model::{Element, Id, MAX_TEXT, Scope};
use crate::parameters::{self, Choices};

type R = Result<Value, String>;

pub(crate) fn systems(s: &mut Session, p: &Value) -> R {
    let c = "classification_systems";
    only(c, p, &["system"])?;
    let list: Vec<Value> = match string(c, p, "system")? {
        Some(id) => vec![system_json(system(&id).ok_or_else(|| bad(c, format!("there's no system `{id}`; there are {}", ids())))?)],
        None => SYSTEMS.iter().map(system_json).collect(),
    };
    let m = &s.model;
    let tables: Vec<Value> = m
        .classification
        .tables
        .iter()
        .map(|(n, t)| json!({"table": n, "system": t.system, "key": t.key, "edition": t.edition, "source": t.source, "codes": t.items.len()}))
        .collect();
    Ok(json!({"systems": list, "loaded": tables, "bindings": m.classification.bindings}))
}

/// What a newer table changes of the one loaded.
pub(crate) fn load_table(s: &mut Session, p: &Value) -> R {
    let c = "classification_table";
    only(c, p, &["path", "system", "table", "name", "edition", "prefix", "remove", "dry_run"])?;
    if flag(c, p, "remove")? {
        let name = string(c, p, "name")?.ok_or_else(|| bad(c, "`name` is the table to take out"))?;
        let m = s.model_mut();
        if m.classification.tables.remove(&name).is_none() {
            return Err(bad(c, format!("there's no table `{name}`")));
        }
        return Ok(json!({"removed": name}));
    }
    let path = string(c, p, "path")?.ok_or_else(|| bad(c, "`path` is the table's .csv or .xlsx"))?;
    let sys_id = string(c, p, "system")?.unwrap_or_else(|| "custom".to_string());
    let sys = system(&sys_id);
    if sys.is_none() && !sys_id.eq_ignore_ascii_case("custom") {
        return Err(bad(c, format!("there's no system `{sys_id}`; there are {}, or custom for a table of your own", ids())));
    }
    let key = string(c, p, "table")?.unwrap_or_default();
    let def = match sys {
        Some(sys) if !sys.tables.is_empty() => {
            Some(sys.table(&key).ok_or_else(|| bad(c, format!("{} has no table `{key}`; it has {}", sys.name, keys(sys))))?)
        }
        Some(sys) => {
            return Err(bad(c, format!("{} has no tables of its own: load another system's table for its Category fields", sys.name)));
        }
        None => None,
    };
    let name = match (string(c, p, "name")?, sys, def) {
        (Some(n), ..) => n.trim().to_string(),
        (None, Some(sys), Some(t)) => sys.table_name(t),
        _ => return Err(bad(c, "`name` is required for a custom table")),
    };
    if name.is_empty() {
        return Err(bad(c, "`name` is required"));
    }
    // A file that holds every table of a system (Uniclass's in one sheet) is cut down to the one asked for.
    let prefix = match string(c, p, "prefix")? {
        Some(x) => Some(x),
        None => def.filter(|t| prefixed(t)).map(|t| t.key.to_string()),
    };
    let mut read = read_table_file(&path, prefix.as_deref()).map_err(|e| bad(c, e))?;
    // A prefix guessed from the table's key that leaves nothing is taken back: the file's codes are written another way.
    if read.items.is_empty() && string(c, p, "prefix")?.is_none() {
        read = read_table_file(&path, None).map_err(|e| bad(c, e))?;
    }
    let was = s.model.classification.tables.get(&name);
    let changed = changes(was, &read.items);
    let report = json!({"table": name, "codes": read.items.len(), "left_out": read.left_out, "changes": changed,
                        "first": read.items.iter().take(5).collect::<Vec<_>>()});
    if flag(c, p, "dry_run")? {
        return Ok(report);
    }
    if was.is_none() && s.model.classification.tables.len() >= MAX_TABLES {
        return Err(bad(c, format!("a project holds up to {MAX_TABLES} tables")));
    }
    let edition = string(c, p, "edition")?.unwrap_or_default();
    let source = std::path::Path::new(&path).file_name().and_then(|f| f.to_str()).unwrap_or_default().chars().take(MAX_TEXT).collect();
    let table = Table {
        system: sys.map_or("custom", |s| s.id).to_string(),
        key: def.map_or(key, |t| t.key.to_string()),
        edition,
        source,
        items: read.items,
    };
    // Its id and GUID come with the library's next sync.
    s.model_mut().classification.tables.insert(name, table);
    Ok(report)
}

/// The `classification_parameters` command: a system's parameters made in the project (with the same GUIDs in every
/// project) and bound to its tables.
pub(crate) fn make_parameters(s: &mut Session, p: &Value) -> R {
    let c = "classification_parameters";
    let mut q = p.clone();
    let dry_run = flag(c, p, "dry_run")?;
    if let Some(o) = q.as_object_mut() {
        o.remove("dry_run");
    }
    let ask: Ask = serde_json::from_value(q).map_err(|e| bad(c, e))?;
    let made = plan(&ask)?;
    let choices =
        Choices { scopes: made.definitions.iter().filter_map(|d| Some((d.name.clone(), d.scope?))).collect(), ..Choices::default() };
    let rows = parameters::plan(&s.model, &made.definitions, &choices);
    let summary: Vec<Value> = rows
        .iter()
        .map(|r| json!({"name": r.here, "status": r.status, "scope": r.scope, "categories": r.categories, "notes": r.notes}))
        .collect();
    if dry_run {
        return Ok(json!({"parameters": summary, "bindings": made.bindings, "notes": made.notes}));
    }
    if let Some(r) = rows.iter().find(|r| r.status == "conflict") {
        return Err(bad(c, format!("`{}`: {}", r.name, r.notes.join("; "))));
    }
    super::parameters::apply(s, &rows, None, "").map_err(|e| e.replace("parameter_import", c))?;
    let m = s.model_mut();
    for b in made.bindings.iter() {
        m.classification.bindings.retain(|x| x.parameter != b.parameter);
        m.classification.bindings.push(b.clone());
    }
    Ok(json!({"parameters": summary, "bindings": made.bindings, "notes": made.notes}))
}

/// Whose value a binding's parameter is, and what it is for.
pub(crate) fn classify(s: &mut Session, p: &Value) -> R {
    let c = "classify";
    only(c, p, &["assign", "dry_run"])?;
    let list: Vec<Assign> = p
        .get("assign")
        .cloned()
        .ok_or_else(|| bad(c, "`assign` is a list of {target, table or parameter, code}"))
        .and_then(|v| serde_json::from_value(v).map_err(|e| bad(c, format!("`assign`: {e}"))))?;
    if list.len() > MAX_ASSIGN {
        return Err(bad(c, format!("up to {MAX_ASSIGN} at once")));
    }
    let mut synced = (*s.model).clone();
    synced.sync_library();
    let mut all = Vec::new();
    let mut rows = Vec::new();
    let mut refused = Vec::new();
    for (n, a) in list.iter().enumerate() {
        match writes(&synced, a) {
            Ok((w, shown)) => {
                rows.push(json!({"target": a.target, "owner": w.first().map(|x| owner_json(&synced, &x.owner)), "set": shown}));
                all.extend(w);
            }
            Err(e) => refused.push(format!("{}: {e}", n + 1)),
        }
    }
    if flag(c, p, "dry_run")? {
        return Ok(json!({"rows": rows, "refused": refused}));
    }
    if !refused.is_empty() {
        let named: Vec<&String> = refused.iter().take(NAMED).collect();
        return Err(bad(
            c,
            format!("{} can't be written: {}", refused.len(), named.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(" | ")),
        ));
    }
    *s.model_mut() = synced;
    let m = s.model_mut();
    for w in all {
        match w.owner {
            Target::Element(id) => {
                if let Some(params) = m.elements.get_mut(id).and_then(Element::params_mut) {
                    match w.value {
                        Some(v) => params.insert(w.parameter, v),
                        None => params.remove(&w.parameter),
                    };
                }
            }
            Target::Type(g) => {
                if let Some(q) = m.parameters.get_mut(&w.parameter) {
                    match w.value {
                        Some(v) => q.type_values.insert(g, v),
                        None => q.type_values.remove(&g),
                    };
                }
            }
        }
    }
    Ok(json!({"rows": rows}))
}

/// What an element or a type holds of a binding's parameter.
pub(crate) fn brief_command(s: &mut Session, p: &Value) -> R {
    let c = "classification_brief";
    only(c, p, &["tables", "rows", "elements", "candidates", "files"])?;
    let files = p.get("files").and_then(Value::as_bool).unwrap_or(false);
    let mut q = p.clone();
    if let Some(o) = q.as_object_mut() {
        o.remove("files");
    }
    let ask: BriefAsk = serde_json::from_value(q).map_err(|e| bad(c, e))?;
    if let Some(r) = ask.rows.as_deref().filter(|r| !r.eq_ignore_ascii_case("all") && !r.eq_ignore_ascii_case("unclassified")) {
        return Err(bad(c, format!("`rows` is `unclassified` or `all`, not `{r}`")));
    }
    let b = brief(&s.model, &ask).map_err(|e| bad(c, e))?;
    Ok(json!({"instructions": instructions(&b, files), "brief": b, "schema": answer_schema()}))
}

/// The `classification_answer` command: an agent's answer checked against the project, nothing written.
pub(crate) fn answer_command(s: &mut Session, p: &Value) -> R {
    let c = "classification_answer";
    only(c, p, &["answer"])?;
    let v = match p.get("answer") {
        Some(Value::String(t)) => json_in(t).ok_or_else(|| bad(c, "the answer holds no JSON object"))?,
        Some(v) if !v.is_null() => v.clone(),
        _ => return Err(bad(c, "`answer` is the agent's answer, as JSON or its text")),
    };
    serde_json::to_value(read_answer(&s.model, &v)).map_err(|e| bad(c, e))
}

/// The `classification_check` command: for each bound parameter, how much is classified, what isn't, and what holds a
/// code its table doesn't.
pub(crate) fn check_command(s: &mut Session, p: &Value) -> R {
    let c = "classification_check";
    only(c, p, &["table"])?;
    let only_table = string(c, p, "table")?;
    let m2 = synced(&s.model);
    let m = m2.as_ref();
    let mut out = Vec::new();
    for b in m.classification.bindings.iter().filter(|b| only_table.as_ref().is_none_or(|t| *t == b.table)) {
        let Some(q) = m.parameters.get(&b.parameter) else {
            out.push(json!({"parameter": b.parameter, "table": b.table, "problem": "the parameter is gone"}));
            continue;
        };
        let table = m.classification.tables.get(&b.table);
        let mut owners: BTreeMap<String, (Target, Vec<Id>)> = BTreeMap::new();
        for (id, e) in elements_for(m, b) {
            let (k, t) = match q.scope {
                Scope::Type => match parameters::type_guid(m, e) {
                    Some(g) => (g.to_string(), Target::Type(g)),
                    None => continue,
                },
                Scope::Instance => (id.to_string(), Target::Element(id)),
            };
            owners.entry(k).or_insert((t, Vec::new())).1.push(id);
        }
        let (mut done, mut missing, mut unknown) = (0usize, Vec::new(), Vec::new());
        for (t, ids) in owners.values() {
            match current(m, b, t) {
                Some(code) if table.is_none_or(|tb| tb.find(code).is_some()) => done += 1,
                Some(code) => unknown.push(json!({"owner": owner_json(m, t), "code": code, "elements": ids.len()})),
                None => missing.push(json!({"owner": owner_json(m, t), "elements": ids.len()})),
            }
        }
        out.push(json!({
            "parameter": b.parameter, "table": b.table, "loaded": table.is_some(), "scope": q.scope,
            "classified": done, "of": owners.len(), "unclassified": missing.iter().take(200).collect::<Vec<_>>(),
            "unclassified_count": missing.len(), "not_in_table": unknown.iter().take(200).collect::<Vec<_>>(),
        }));
    }
    Ok(json!({"bindings": out}))
}

impl Brief {
    /// The brief cut into briefs of up to `n` rows, each with the candidates of the categories its rows are.
    pub fn chunks(&self, n: usize) -> Vec<Brief> {
        let n = n.max(1);
        self.rows
            .chunks(n)
            .map(|rows| {
                let cats: BTreeSet<&str> = rows.iter().map(|r| r.category.as_str()).collect();
                let tables: BTreeSet<&String> = rows.iter().flat_map(|r| r.tables.keys()).collect();
                let candidates = self
                    .candidates
                    .iter()
                    .filter(|(t, _)| tables.contains(t))
                    .map(|(t, by)| {
                        (t.clone(), by.iter().filter(|(c, _)| cats.contains(c.as_str())).map(|(c, l)| (c.clone(), l.clone())).collect())
                    })
                    .collect();
                let tables = self
                    .tables
                    .iter()
                    .filter(|x| x.get("table").and_then(Value::as_str).is_some_and(|t| tables.iter().any(|n| n.as_str() == t)))
                    .cloned()
                    .collect();
                Brief { tables, rows: rows.to_vec(), candidates }
            })
            .collect()
    }
}
