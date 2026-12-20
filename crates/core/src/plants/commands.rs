//! The plant database's commands: `plant_database` (the project's databases and their plants), `plant_search`,
//! `plant_database_import` and `plant_database_export`, and `type {category: planting, …}`, which gives a planting
//! family's type its plant ([planting](../../../../docs/areas/planting.md)).

use std::collections::BTreeMap;
use std::io::Read as _;

use serde_json::{Value, json};

use crate::commands::{absent, bad, choice, flag, only, string, within};
use crate::engine::Session;
use crate::family::Category;
use crate::ids::Guid;
use crate::library::Kind;
use crate::model::Model;
use crate::plants::database::{self, MAX_DATABASES, PlantDatabase, Query, USED};
use crate::plants::exchange::{self, Format, MAX_FILE};
use crate::plants::generic;
use crate::plants::params::TypePlant;
use crate::plants::{Entry, HABITS, LEAVES, LIGHT, REGIONS, WATER, check_entry, guid_of, library};

type R = Result<Value, String>;

/// A plant as a row of a search or a list tells it.
fn row(m: &Model, e: &Entry, database: Option<&str>, language: &str) -> Value {
    json!({
        "guid": e.guid,
        "id": database.and_then(|d| m.library.id(&Kind::Plant, &format!("{d}: {}", e.botanical))),
        "botanical": e.botanical,
        "common": e.common_in(language),
        "family": e.family,
        "habit": e.habit,
        "height": e.mature_height,
        "water_need": e.water_need,
        "light": e.light,
        "source": database.unwrap_or("library"),
    })
}

/// The GUIDs `v` names: one or a list, each a GUID or a botanical name.
fn plants_named(c: &str, m: &Model, v: &Value, key: &str) -> Result<Vec<Guid>, String> {
    let one = |v: &Value| match v {
        Value::String(t) => database::named(m, t).map_err(|e| bad(c, e)),
        _ => Err(bad(c, format!("`{key}`: a plant is its GUID or its botanical name, not {v}"))),
    };
    match v {
        Value::Array(a) if a.len() <= database::MAX_PLANTS => a.iter().map(one).collect(),
        Value::Array(_) => Err(bad(c, format!("`{key}`: up to {} plants at once", database::MAX_PLANTS))),
        v => Ok(vec![one(v)?]),
    }
}

/// The place of database `name` among the project's, made (empty) when it isn't there.
fn database_mut<'m>(c: &str, m: &'m mut Model, name: &str) -> Result<&'m mut PlantDatabase, String> {
    if !m.plant_databases.iter().any(|d| d.name == name) {
        if m.plant_databases.len() >= MAX_DATABASES {
            return Err(bad(c, format!("the project holds up to {MAX_DATABASES} plant databases")));
        }
        m.plant_databases.push(PlantDatabase { name: name.to_string(), entries: Vec::new() });
    }
    m.plant_databases.iter_mut().find(|d| d.name == name).ok_or_else(|| bad(c, format!("no plant database `{name}`")))
}

/// `plant_database`.
pub fn plant_database(s: &mut Session, p: &Value) -> R {
    let c = "plant_database";
    only(c, p, &["name", "create", "rename", "remove", "add", "set", "delete", "copy_from_library", "plants"])?;
    let Some(name) = string(c, p, "name")? else {
        // The databases and the library, listed.
        if p.as_object().is_some_and(|o| !o.is_empty()) {
            return Err(bad(c, "`name`, the database to change, is required; with no parameters it lists them"));
        }
        let m = &s.model;
        let listed: Vec<Value> = m
            .plant_databases
            .iter()
            .map(|d| {
                let linked = d.entries.iter().filter(|e| !database::linked_by(m, e.guid).is_empty()).count();
                json!({"name": d.name, "id": m.library.id(&Kind::PlantDatabase, &d.name), "plants": d.entries.len(), "linked": linked})
            })
            .collect();
        let shipped = library();
        let mut by_habit: BTreeMap<&str, usize> = BTreeMap::new();
        for e in shipped.iter().flat_map(|l| l.entries.iter()) {
            *by_habit.entry(e.habit.as_str()).or_default() += 1;
        }
        return Ok(json!({
            "databases": listed,
            "library": {
                "version": shipped.map(|l| l.version.as_str()),
                "plants": shipped.map_or(0, |l| l.entries.len()),
                "by_habit": by_habit,
                "licences": shipped.map(|l| &l.licences),
            },
        }));
    };
    let asked = ["create", "rename", "remove", "add", "set", "delete", "copy_from_library", "plants"]
        .iter()
        .filter(|k| !absent(p.get(**k)))
        .count();
    if asked > 1 {
        return Err(bad(c, "one change at a time: create, rename, remove, add, set, delete or copy_from_library"));
    }
    let language = s.model.language.code();
    if asked == 0 || !absent(p.get("plants")) {
        // The database's plants, listed.
        let m = &s.model;
        let d = m.plant_database(&name).ok_or_else(|| bad(c, format!("no plant database `{name}`: `plant_database {{}}` lists them")))?;
        return Ok(json!({"name": d.name, "plants": d.entries.iter().map(|e| row(m, e, Some(&d.name), language)).collect::<Vec<_>>()}));
    }
    if flag(c, p, "create")? {
        if s.model.plant_database(&name).is_some() {
            return Err(bad(c, format!("there is a plant database `{name}` already")));
        }
        database_mut(c, s.model_mut(), &name)?;
        return Ok(json!({"name": name, "plants": 0}));
    }
    if let Some(to) = string(c, p, "rename")? {
        if s.model.plant_database(&to).is_some() {
            return Err(bad(c, format!("there is a plant database `{to}` already")));
        }
        let m = s.model_mut();
        let d = m.plant_databases.iter_mut().find(|d| d.name == name).ok_or_else(|| bad(c, format!("no plant database `{name}`")))?;
        let plants: Vec<String> = d.entries.iter().map(|e| e.botanical.clone()).collect();
        d.name = to.clone();
        // Its id and its plants' go with the name.
        m.library.renamed(&Kind::PlantDatabase, &name, &to);
        for b in plants {
            m.library.renamed(&Kind::Plant, &format!("{name}: {b}"), &format!("{to}: {b}"));
        }
        return Ok(json!({"name": to}));
    }
    let linked = |m: &Model, e: &Entry| {
        let by = database::linked_by(m, e.guid);
        match by.is_empty() {
            true => Ok(()),
            false => Err(bad(c, format!("Plant {} is linked by types {}: relink them first", e.botanical, by.join(", ")))),
        }
    };
    if flag(c, p, "remove")? {
        let m = &s.model;
        let d = m.plant_database(&name).ok_or_else(|| bad(c, format!("no plant database `{name}`")))?;
        for e in &d.entries {
            // A plant the library holds too stays linked: the link falls back to the library's.
            if library().is_none_or(|l| !l.entries.iter().any(|x| x.guid == e.guid)) {
                linked(m, e)?;
            }
        }
        let count = d.entries.len();
        s.model_mut().plant_databases.retain(|d| d.name != name);
        return Ok(json!({"removed": name, "plants": count}));
    }
    if let Some(v) = p.get("delete").filter(|v| !v.is_null()) {
        let m = &s.model;
        let gone = plants_named(c, m, v, "delete")?;
        let d = m.plant_database(&name).ok_or_else(|| bad(c, format!("no plant database `{name}`")))?;
        for g in &gone {
            let e = d.entries.iter().find(|e| e.guid == *g).ok_or_else(|| bad(c, format!("plant {g} is not in database `{name}`")))?;
            if library().is_none_or(|l| !l.entries.iter().any(|x| x.guid == e.guid)) {
                linked(m, e)?;
            }
        }
        if let Some(d) = s.model_mut().plant_databases.iter_mut().find(|d| d.name == name) {
            d.entries.retain(|e| !gone.contains(&e.guid));
        }
        return Ok(json!({"name": name, "deleted": gone}));
    }
    if let Some(v) = p.get("copy_from_library").filter(|v| !v.is_null()) {
        let wanted = plants_named(c, &s.model, v, "copy_from_library")?;
        let shipped = library().ok_or_else(|| bad(c, "this build has no plant library"))?;
        let mut copied = Vec::new();
        for g in wanted {
            let entry =
                shipped.entries.iter().find(|e| e.guid == g).ok_or_else(|| bad(c, format!("plant {g} is not the library's")))?.clone();
            let m = s.model_mut();
            // One the project kept as it was when linked moves to the database it is to be changed in.
            if let Some(held) = m.plant_databases.iter().find(|d| d.entries.iter().any(|e| e.guid == g)).map(|d| d.name.clone()) {
                if held != USED || name == USED {
                    return Err(bad(c, format!("plant {} is in database `{held}` already", entry.botanical)));
                }
                let moved = m.plant_databases.iter_mut().find(|d| d.name == USED).and_then(|d| {
                    let at = d.entries.iter().position(|e| e.guid == g)?;
                    Some(d.entries.remove(at))
                });
                m.plant_databases.retain(|d| d.name != USED || !d.entries.is_empty());
                database_mut(c, m, &name)?.entries.push(moved.unwrap_or(entry.clone()));
            } else {
                database_mut(c, m, &name)?.entries.push(entry.clone());
            }
            copied.push(json!({"guid": g, "botanical": entry.botanical}));
        }
        if let Some(d) = s.model_mut().plant_databases.iter_mut().find(|d| d.name == name) {
            d.entries.sort_by(|a, b| a.botanical.cmp(&b.botanical));
        }
        return Ok(json!({"name": name, "copied": copied}));
    }
    if let Some(v) = p.get("add").filter(|v| !v.is_null()) {
        let mut given = v.clone();
        let Some(o) = given.as_object_mut() else {
            return Err(bad(c, "`add` is a plant: {botanical, habit, mature_height: [from, to], …}"));
        };
        o.entry("toxic_pets").or_insert(json!("unknown"));
        o.entry("sources").or_insert(json!({}));
        let mut entry: Entry = serde_json::from_value(given).map_err(|e| bad(c, format!("`add`: {e}")))?;
        check_entry(&entry, None).map_err(|e| bad(c, format!("`add`: {e}")))?;
        let matched = identify(&mut entry);
        if let Some((_, held)) = s.model.plant(entry.guid).filter(|(_, d)| d.is_some()) {
            return Err(bad(
                c,
                format!("plant {} is in database `{}` already: change it there (`set`)", entry.botanical, held.unwrap_or_default()),
            ));
        }
        let (guid, botanical) = (entry.guid, entry.botanical.clone());
        let d = database_mut(c, s.model_mut(), &name)?;
        d.entries.push(entry);
        d.entries.sort_by(|a, b| a.botanical.cmp(&b.botanical));
        return Ok(json!({"name": name, "guid": guid, "botanical": botanical, "matched_library": matched}));
    }
    if let Some(v) = p.get("set").filter(|v| !v.is_null()) {
        let Some(patch) = v.as_object() else { return Err(bad(c, "`set` is {guid, …the plant's fields to change}")) };
        let which = patch.get("guid").ok_or_else(|| bad(c, "`set` names its plant by `guid` (or its botanical name there)"))?;
        let g = plants_named(c, &s.model, which, "set.guid")?.first().copied().unwrap_or_default();
        let m = &s.model;
        let d = m.plant_database(&name).ok_or_else(|| bad(c, format!("no plant database `{name}`")))?;
        let old = d.entries.iter().find(|e| e.guid == g).ok_or_else(|| {
            bad(c, format!("plant {g} is not in database `{name}`: a plant of the library is copied first (`copy_from_library`)"))
        })?;
        let mut now = serde_json::to_value(old).map_err(|e| bad(c, e))?;
        for (k, v) in patch.iter().filter(|(k, _)| *k != "guid") {
            now[k] = v.clone();
        }
        now["guid"] = json!(g);
        let entry: Entry = serde_json::from_value(now).map_err(|e| bad(c, format!("`set`: {e}")))?;
        check_entry(&entry, None).map_err(|e| bad(c, format!("`set`: {e}")))?;
        let (was, botanical) = (old.botanical.clone(), entry.botanical.clone());
        let m = s.model_mut();
        if let Some(e) = m.plant_databases.iter_mut().find(|d| d.name == name).and_then(|d| d.entries.iter_mut().find(|e| e.guid == g)) {
            *e = entry;
        }
        if was != botanical {
            m.library.renamed(&Kind::Plant, &format!("{name}: {was}"), &format!("{name}: {botanical}"));
        }
        if let Some(d) = m.plant_databases.iter_mut().find(|d| d.name == name) {
            d.entries.sort_by(|a, b| a.botanical.cmp(&b.botanical));
        }
        return Ok(json!({"name": name, "guid": g, "botanical": botanical, "linked_by": database::linked_by(&s.model, g)}));
    }
    Err(bad(c, "nothing to do: create, rename, remove, add, set, delete or copy_from_library"))
}

/// `entry` given the GUID it is known by, where it has none: the library's plant of its name's (an accepted name or a
/// synonym), else its own name's. Whether the library's was taken.
fn identify(entry: &mut Entry) -> bool {
    if !entry.guid.is_nil() {
        return false;
    }
    let shipped = library().and_then(|l| l.find(&entry.botanical));
    entry.guid = shipped.map_or_else(|| guid_of(&entry.botanical), |e| e.guid);
    shipped.is_some()
}

/// `plant_search`.
pub fn plant_search(s: &mut Session, p: &Value) -> R {
    let c = "plant_search";
    only(
        c,
        p,
        &[
            "query",
            "habit",
            "leaf",
            "water_need",
            "light",
            "uses",
            "region",
            "min_temp_c",
            "height",
            "source",
            "language",
            "limit",
            "offset",
        ],
    )?;
    let m = &s.model;
    let mut habits: Vec<&str> = HABITS.to_vec();
    habits.push("tree");
    let one = |key: &str, among: &[&str]| -> Result<Option<String>, String> {
        Ok(match choice(c, p, key, among, "")? {
            "" => None,
            v => Some(v.to_string()),
        })
    };
    let height = match p.get("height") {
        v if absent(v) => None,
        Some(Value::Array(a)) => match a.iter().map(Value::as_f64).collect::<Option<Vec<f64>>>().as_deref() {
            Some(&[lo, hi]) if lo.is_finite() && hi.is_finite() && 0.0 <= lo && lo <= hi => Some([lo, hi]),
            _ => return Err(bad(c, "`height` is [from, to], mm, in order")),
        },
        _ => return Err(bad(c, "`height` is [from, to], mm, in order")),
    };
    let q = Query {
        text: string(c, p, "query")?.unwrap_or_default().chars().take(200).collect(),
        habit: one("habit", &habits)?,
        leaf: one("leaf", &LEAVES)?,
        water_need: one("water_need", &WATER)?,
        light: one("light", &LIGHT)?,
        uses: string(c, p, "uses")?,
        region: one("region", &REGIONS)?,
        min_temp_c: if absent(p.get("min_temp_c")) { None } else { Some(within(c, p, "min_temp_c", 0.0, -90.0, 30.0)?) },
        height,
        source: string(c, p, "source")?,
    };
    if let Some(source) = q.source.as_ref().filter(|x| *x != "library" && m.plant_database(x).is_none()) {
        return Err(bad(c, format!("`source`: no plant database `{source}`; `library` is the shipped one")));
    }
    let language = string(c, p, "language")?.unwrap_or_else(|| m.language.code().to_string());
    let limit = within(c, p, "limit", 50.0, 1.0, 1000.0)? as usize;
    let offset = within(c, p, "offset", 0.0, 0.0, 1.0e7)? as usize;
    let found = database::search(m, &q);
    Ok(json!({
        "total": found.len(),
        "rows": found.iter().skip(offset).take(limit).map(|(e, d)| row(m, e, *d, &language)).collect::<Vec<_>>(),
    }))
}

/// The file at `path`, read no further than a plant database may be.
fn read(c: &str, path: &str) -> Result<String, String> {
    let file = std::fs::File::open(path).map_err(|e| bad(c, format!("{path}: {e}")))?;
    let mut text = String::new();
    file.take(MAX_FILE + 1).read_to_string(&mut text).map_err(|e| bad(c, format!("{path}: {e}")))?;
    if text.len() as u64 > MAX_FILE {
        return Err(bad(c, format!("{path} is more than the {} a plant database file may be", crate::memory::bytes(MAX_FILE))));
    }
    Ok(text)
}

fn format_of(c: &str, p: &Value, path: &str) -> Result<Format, String> {
    match choice(c, p, "format", &["xml", "csv", "json"], "")? {
        "" => Format::of_path(path)
            .ok_or_else(|| bad(c, format!("{path}: `format` (xml, csv or json) is required where the file's name doesn't say"))),
        named => Format::named(named).ok_or_else(|| bad(c, "`format` is xml, csv or json")),
    }
}

/// `plant_database_import`.
pub fn plant_database_import(s: &mut Session, p: &Value) -> R {
    let c = "plant_database_import";
    only(c, p, &["path", "name", "format"])?;
    let path = string(c, p, "path")?.ok_or_else(|| bad(c, "`path`, the file to read, is required"))?;
    let format = format_of(c, p, &path)?;
    let text = read(c, &path)?;
    let mut held = match format {
        Format::Csv => exchange::read_csv(&text),
        Format::Xml => exchange::read_xml(&text).map_err(|e| bad(c, format!("{path}: {e}")))?,
        Format::Json => exchange::read_json(&text).map_err(|e| bad(c, format!("{path}: {e}")))?,
    };
    let stem = std::path::Path::new(&path).file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let name = string(c, p, "name")?.or(held.name.take()).filter(|n| !n.trim().is_empty()).unwrap_or(stem);
    let (mut read, mut matched, mut refused) = (0, Vec::new(), Vec::new());
    refused.extend(held.refused.iter().map(|(line, why)| json!({"line": line, "why": why})));
    let mut taken: Vec<Entry> = Vec::new();
    for (n, mut entry) in held.entries.into_iter().enumerate() {
        if identify(&mut entry) {
            matched.push(entry.botanical.clone());
        }
        // In another database of the project, or twice in the file: left where it is.
        let elsewhere = s.model.plant_databases.iter().find(|d| d.name != name && d.entries.iter().any(|e| e.guid == entry.guid));
        if let Some(d) = elsewhere {
            refused.push(json!({"line": n + 1, "why": format!("plant {} is in database `{}` already", entry.botanical, d.name)}));
            continue;
        }
        if taken.iter().any(|e| e.guid == entry.guid || e.botanical == entry.botanical) {
            refused.push(json!({"line": n + 1, "why": format!("plant {} is in the file twice", entry.botanical)}));
            continue;
        }
        read += 1;
        taken.push(entry);
    }
    if read == 0 && s.model.plant_database(&name).is_none() {
        return Err(bad(
            c,
            format!(
                "{path} holds no plant that could be read: {}",
                refused.first().map_or("it is empty".to_string(), |r| r["why"].as_str().unwrap_or_default().to_string())
            ),
        ));
    }
    let m = s.model_mut();
    let d = database_mut(c, m, &name)?;
    // A plant the database has already is the file's now.
    d.entries.retain(|e| !taken.iter().any(|t| t.guid == e.guid || t.botanical == e.botanical));
    d.entries.extend(taken);
    d.entries.sort_by(|a, b| a.botanical.cmp(&b.botanical));
    let plants = d.entries.len();
    Ok(json!({"name": name, "read": read, "plants": plants, "matched_library": matched, "refused": refused, "left_out": held.left_out}))
}

/// `plant_database_export`.
pub fn plant_database_export(s: &mut Session, p: &Value) -> R {
    let c = "plant_database_export";
    only(c, p, &["path", "name", "guids", "format"])?;
    let path = string(c, p, "path")?.ok_or_else(|| bad(c, "`path`, the file to write, is required"))?;
    let format = format_of(c, p, &path)?;
    let m = &s.model;
    let shipped = library();
    let mut notes: BTreeMap<String, String> = BTreeMap::new();
    let of_library = |notes: &mut BTreeMap<String, String>| {
        if let Some(l) = shipped {
            notes.insert("version".into(), format!("BIMCraft's plant library, fetched {}", l.version));
            notes.extend(l.licences.iter().map(|(k, v)| (k.clone(), v.clone())));
        }
    };
    let (name, entries): (String, Vec<&Entry>) = match (string(c, p, "name")?, p.get("guids").filter(|v| !v.is_null())) {
        (Some(_), Some(_)) => return Err(bad(c, "`name` and `guids` are two ways to say what to write: give one")),
        (None, None) => return Err(bad(c, "`name` (a database, or `library` for the shipped one) or `guids` is required")),
        (Some(n), None) if n == "library" => {
            of_library(&mut notes);
            ("BIMCraft plant library".into(), shipped.map(|l| l.entries.iter().collect()).unwrap_or_default())
        }
        (Some(n), None) => {
            let d = m.plant_database(&n).ok_or_else(|| bad(c, format!("no plant database `{n}`; `library` is the shipped one")))?;
            if d.name == USED {
                of_library(&mut notes);
            }
            (n, d.entries.iter().collect())
        }
        (None, Some(v)) => {
            let found: Vec<(&Entry, Option<&str>)> = plants_named(c, m, v, "guids")?.into_iter().filter_map(|g| m.plant(g)).collect();
            if found.iter().any(|(_, d)| d.is_none()) {
                of_library(&mut notes);
            }
            ("Plants".into(), found.into_iter().map(|(e, _)| e).collect())
        }
    };
    let text = exchange::write(format, &name, &entries, &notes);
    std::fs::write(&path, text).map_err(|e| bad(c, format!("{path}: {e}")))?;
    Ok(
        json!({"path": path, "plants": entries.len(), "format": match format { Format::Xml => "xml", Format::Csv => "csv", Format::Json => "json" }}),
    )
}

/// `type {category: planting, family, name, plant?, values?}`: a planting family's type and its plant.
pub fn plant_type(s: &mut Session, p: &Value) -> R {
    let c = "type";
    only(c, p, &["category", "family", "name", "plant", "values"])?;
    let family = string(c, p, "family")?.ok_or_else(|| bad(c, "a planting type is a family's: `family` is required"))?;
    let ty = string(c, p, "name")?.ok_or_else(|| bad(c, "`name`, the type's, is required"))?;
    let m = &s.model;
    let f = m.families.get(&family).ok_or_else(|| bad(c, format!("no family `{family}`")))?;
    if f.category != Category::Planting {
        return Err(bad(c, format!("family `{family}` is no planting family: only a planting family's types have plants")));
    }
    let mut of = f.plants.get(&ty).cloned().unwrap_or_default();
    let before = of.plant;
    let mut replaced: Vec<String> = Vec::new();
    let mut keep = None;
    match p.get("plant") {
        None => {}
        Some(Value::Null) => of.plant = None,
        Some(Value::String(text)) => {
            let g = database::named(m, text).map_err(|e| bad(c, e))?;
            // What was typed while it had no plant gives way to the plant's; what its entry leaves empty stays typed.
            let own = match m.plant(g) {
                Some((e, _)) => {
                    replaced = crate::plants::params::shadowed(&of.own, e);
                    crate::plants::params::beside(&of.own, e)
                }
                None => {
                    replaced = of.own.typed();
                    Default::default()
                }
            };
            of = TypePlant { plant: Some(g), own };
            keep = Some(g);
        }
        Some(v) => return Err(bad(c, format!("`plant` is a plant's GUID or its botanical name, or null for none, not {v}"))),
    }
    if let Some(v) = p.get("values").filter(|v| !v.is_null()) {
        let Some(patch) = v.as_object() else { return Err(bad(c, "`values` is {parameter: value, …}: the plant's values, typed")) };
        // Linked, what its plant's database gives is the database's: only what the entry leaves empty is typed.
        if let Some(g) = of.plant {
            let Some((e, _)) = m.plant(g) else {
                return Err(bad(c, format!("type `{family}: {ty}` is linked to plant {g}, which no database holds: relink or unlink it")));
            };
            if let Some(k) = patch.keys().find(|k| crate::plants::params::given(e, k)) {
                return Err(bad(
                    c,
                    format!(
                        "`{k}` of type `{family}: {ty}` is its plant's, `{}`, in the plant database: change it in the Plant Database, or unlink the type (`plant: null`)",
                        e.botanical
                    ),
                ));
            }
        }
        let mut now = serde_json::to_value(&of.own).map_err(|e| bad(c, e))?;
        for (k, v) in patch {
            now[k] = v.clone();
        }
        if let Some(o) = now.as_object_mut() {
            o.retain(|_, v| !v.is_null());
        }
        of.own = serde_json::from_value(now).map_err(|e| bad(c, format!("`values`: {e}")))?;
        of.own.check().map_err(|e| bad(c, format!("`values`: {e}")))?;
    }
    // Linked to a plant (another than it had), a type of the plant family takes the 3D model and plan symbol of how it
    // grows, at once.
    let shape = keep
        .filter(|g| before != Some(*g) && generic::draws(f))
        .and_then(|g| m.plant(g))
        .map(|(e, _)| generic::model_of(&e.habit))
        .filter(|g| generic::model_said(f, &ty).is_none_or(|(_, now)| now.name != g.name) || generic::plan_symbol(f, &ty) != g.symbol);
    let m = s.model_mut();
    if let Some(g) = keep {
        database::keep(m, g);
    }
    if let (Some(g), Some(f)) = (shape, m.families.get_mut(&family)) {
        let values = f.types.entry(ty.clone()).or_default();
        values.insert(generic::MODEL.to_string(), json!(g.name));
        values.insert(generic::PLAN_SYMBOL.to_string(), json!(g.symbol));
    }
    let made = match m.families.get_mut(&family) {
        Some(f) => {
            let made = !f.types.contains_key(&ty);
            f.types.entry(ty.clone()).or_default();
            match of == TypePlant::default() {
                true => {
                    f.plants.remove(&ty);
                }
                false => {
                    f.plants.insert(ty.clone(), of);
                }
            }
            made
        }
        None => false,
    };
    let m = &s.model;
    let told = m.families.get(&family).and_then(|f| crate::plants::params::told(m, f, &ty));
    // A linked type whose 3D model or plan symbol was changed from those of how its plant grows: they are suggested
    // back, and nothing is changed.
    let offer = m.families.get(&family).and_then(|f| {
        let (_, now) = generic::model_said(f, &ty)?;
        let habit = f.plants.get(&ty).and_then(|t| t.plant).and_then(|g| m.plant(g)).map(|(e, _)| e.habit.as_str())?;
        let wanted = generic::model_of(habit);
        let symbol = generic::plan_symbol(f, &ty);
        (wanted.name != now.name || wanted.symbol != symbol).then(|| {
            json!({
                "model": wanted.name,
                "symbol": wanted.symbol,
                "note": format!(
                    "this plant grows as `{habit}`, which the 3D model `{}` and the plan symbol `{}` draw; this type's are `{}` and `{symbol}`: `family {{name, types: {{type: {{\"Model\": \"{}\", \"Plan Symbol\": \"{}\"}}}}}}` changes them",
                    wanted.name, wanted.symbol, now.name, wanted.name, wanted.symbol
                ),
            })
        })
    });
    let shaped = shape.map(|g| json!({"model": g.name, "symbol": g.symbol}));
    Ok(json!({"family": family, "type": ty, "made": made, "plant": told, "replaced": replaced, "shaped": shaped, "suggested_model": offer}))
}

/// The colour a plant's foliage material is given: its entry's, else a green by how it keeps its leaves.
fn foliage_color(e: &Entry) -> [u8; 3] {
    let said = e.foliage_color.as_deref().and_then(|c| {
        let hex = c.strip_prefix('#').filter(|h| h.len() == 6)?;
        let part = |i: usize| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok();
        Some([part(0)?, part(2)?, part(4)?])
    });
    said.unwrap_or(match e.leaf.as_deref() {
        Some("evergreen") => generic::EVERGREEN_COLOR,
        Some(_) => generic::DECIDUOUS_COLOR,
        None => generic::FOLIAGE_COLOR,
    })
}

/// `plant {plant | habit, family?}`: a plant's type, ready to place, in the plant family, its 3D model and plan symbol
/// those of how it grows.
pub fn plant(s: &mut Session, p: &Value) -> R {
    let c = "plant";
    only(c, p, &["plant", "habit", "family"])?;
    let m = &s.model;
    let language = m.language;
    let named = string(c, p, "plant")?;
    let habit = string(c, p, "habit")?;
    let found = match (&named, &habit) {
        (Some(text), None) => Some(database::named(m, text).map_err(|e| bad(c, e))?),
        (None, Some(h)) if HABITS.contains(&h.as_str()) => None,
        (None, Some(h)) => return Err(bad(c, format!("`habit` is one of {}, not `{h}`", HABITS.join(", ")))),
        _ => return Err(bad(c, "give `plant`, a plant's GUID or botanical name, or `habit` for a type of one way of growing")),
    };
    let entry = found.and_then(|g| m.plant(g)).map(|(e, _)| e.clone());
    let model = generic::model_of(entry.as_ref().map_or(habit.as_deref().unwrap_or_default(), |e| e.habit.as_str()));
    // The family: the one asked for, a planting family, or the project's plant family, loaded if it has none.
    let (family, loaded) = match string(c, p, "family")? {
        Some(name) => match m.families.get(&name) {
            Some(f) if f.category == Category::Planting => (name, None),
            Some(_) => return Err(bad(c, format!("family `{name}` is no planting family"))),
            None => return Err(bad(c, format!("no family `{name}`"))),
        },
        None => match generic::plant_family(m) {
            Some(name) => (name.to_string(), None),
            None => {
                let (name, f) = generic::family(language).ok_or_else(|| bad(c, "the plant family could not be made"))?;
                if m.families.contains_key(&name) {
                    return Err(bad(c, format!("family `{name}` is not the plant family any more: name a `family` to use")));
                }
                (name, Some(f))
            }
        },
    };
    let m = s.model_mut();
    if let Some(f) = loaded.clone() {
        m.families.insert(family.clone(), f);
    }
    // What the plant family is made of, in a project begun before it had it.
    for (name, color) in [(generic::FOLIAGE, generic::FOLIAGE_COLOR), (generic::BARK, generic::BARK_COLOR)] {
        let name = language.word(name).to_string();
        m.materials.entry(name).or_insert_with(|| crate::model::Material { color, ..Default::default() });
    }
    let draws = m.families.get(&family).is_some_and(generic::draws);
    let taken = |m: &crate::model::Model, n: &str| m.families.get(&family).is_some_and(|f| f.types.contains_key(n));
    let free = |m: &crate::model::Model, base: &str| {
        let mut ty = base.to_string();
        let mut n = 2;
        while taken(m, &ty) && n < 1000 {
            ty = format!("{base} ({n})");
            n += 1;
        }
        ty
    };
    let Some(entry) = entry else {
        // A way of growing alone: the type of the family that draws it, made if it has none.
        let has = m.families.get(&family).and_then(|f| {
            f.types
                .keys()
                .find(|ty| generic::model_said(f, ty).is_some_and(|(_, g)| g.name == model.name) && !f.plants.contains_key(*ty))
                .cloned()
        });
        let (ty, made) = match (has, draws) {
            (Some(ty), _) => (ty, false),
            (None, true) => {
                let ty = free(m, language.word(model.name));
                if let Some(f) = m.families.get_mut(&family) {
                    f.types.insert(ty.clone(), generic::type_values(model).into_iter().collect());
                }
                (ty, true)
            }
            (None, false) => (m.families.get(&family).and_then(|f| f.types.keys().next().cloned()).unwrap_or_default(), false),
        };
        return Ok(json!({"family": family, "type": ty, "made": made, "loaded": loaded.is_some(), "model": model.name}));
    };
    database::keep(m, entry.guid);
    // Its type: the one of the family already linked to it, or a new one named as the plant is.
    let linked = m.families.get(&family).and_then(|f| f.plants.iter().find(|(_, t)| t.plant == Some(entry.guid)).map(|(ty, _)| ty.clone()));
    let (ty, made) = match linked {
        Some(ty) => (ty, false),
        None => {
            let ty = free(m, &entry.botanical);
            // Its foliage: a material of its own, in its entry's colour, where the family has one to set.
            let foliage = format!("{} - {}", language.word(generic::FOLIAGE), entry.botanical);
            let color = foliage_color(&entry);
            let has = |f: &crate::family::Family, name: &str| f.parameters.iter().any(|q| q.name == name && !q.instance);
            let dressed = m.families.get(&family).is_some_and(|f| has(f, generic::FOLIAGE));
            if dressed {
                m.materials.entry(foliage.clone()).or_insert_with(|| crate::model::Material { color, ..Default::default() });
            }
            if let Some(f) = m.families.get_mut(&family) {
                let mut values: BTreeMap<String, Value> =
                    if draws { generic::type_values(model).into_iter().collect() } else { BTreeMap::new() };
                if dressed {
                    values.insert(generic::FOLIAGE.to_string(), json!(foliage));
                }
                f.types.insert(ty.clone(), values);
                f.plants.insert(ty.clone(), TypePlant { plant: Some(entry.guid), own: Default::default() });
            }
            (ty, true)
        }
    };
    let m = &s.model;
    let told = m.families.get(&family).and_then(|f| crate::plants::params::told(m, f, &ty));
    Ok(json!({"family": family, "type": ty, "made": made, "loaded": loaded.is_some(), "model": model.name, "plant": told}))
}
