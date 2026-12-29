//! `type_catalog`: a family's types from a type catalog, the `.txt` manufacturers put beside a Revit family. Its layout is the
//! one the plain-text files users hold show: a first row of `Name##KIND##UNITS` columns after an empty cell, then a row for
//! each type, its name first, parted by `;` or `,`. The file is hostile: what can't be read is listed in `left_out`.

use std::collections::{BTreeMap, BTreeSet};

use super::{R, Session, Value, bad, flag, json, only, string};
use crate::family::{Category, Family, Kind, MAX_PARAMETERS, MAX_TYPES, Parameter};
use crate::model::{MAX_TEXT, Material};
use crate::parameters::table::{bytes_of, decode, read_csv, stem};

/// The most lines `left_out` lists.
const MAX_LEFT_OUT: usize = 200;
/// The largest whole number a column of an unknown kind is taken as a count for: past it, it's more likely a code.
const MAX_COUNT: u32 = 99;

/// A column: its parameter, what kind of values it says it holds, and what one of its unit is in the family's own.
struct Column {
    at: usize,
    name: String,
    kind: Option<Kind>,
    scale: f64,
}

/// What a column's `KIND` and `UNITS` say: its kind (none for `OTHER`, which says nothing) and its unit's factor.
fn measure(kind: &str, unit: &str) -> Result<(Option<Kind>, f64), String> {
    let (kind, unit) = (kind.trim().to_uppercase(), unit.trim().to_uppercase());
    let unknown = || format!("its unit `{unit}` is not one this reads");
    Ok(match kind.as_str() {
        "" | "OTHER" => (None, 1.0),
        "LENGTH" => {
            let mm = match unit.as_str() {
                "MILLIMETERS" => 1.0,
                "CENTIMETERS" => 10.0,
                "DECIMETERS" => 100.0,
                "METERS" => 1000.0,
                "INCHES" | "DECIMAL_INCHES" => 25.4,
                "FEET" | "DECIMAL_FEET" => 304.8,
                _ => return Err(unknown()),
            };
            (Some(Kind::Length), mm)
        }
        "AREA" => match unit.as_str() {
            "SQUARE_MILLIMETERS" => (Some(Kind::Area), 1.0),
            "SQUARE_CENTIMETERS" => (Some(Kind::Area), 100.0),
            "SQUARE_METERS" => (Some(Kind::Area), 1.0e6),
            _ => return Err(unknown()),
        },
        "VOLUME" => match unit.as_str() {
            "CUBIC_MILLIMETERS" => (Some(Kind::Volume), 1.0),
            "CUBIC_CENTIMETERS" => (Some(Kind::Volume), 1.0e3),
            "LITERS" => (Some(Kind::Volume), 1.0e6),
            "CUBIC_METERS" => (Some(Kind::Volume), 1.0e9),
            _ => return Err(unknown()),
        },
        "ANGLE" => match unit.as_str() {
            "DEGREES" | "DECIMAL_DEGREES" => (Some(Kind::Angle), 1.0),
            "RADIANS" => (Some(Kind::Angle), 180.0 / std::f64::consts::PI),
            _ => return Err(unknown()),
        },
        // Volts, watts, amperes…: a family here has no kind for them, so the number as the file gives it.
        _ => (Some(Kind::Number), 1.0),
    })
}

/// A number with a decimal point or a decimal comma; none for one with both, which may mean either.
fn number(text: &str) -> Option<f64> {
    let t = text.trim();
    if t.contains('.') && t.contains(',') {
        return None;
    }
    t.replace(',', ".").parse::<f64>().ok().filter(|x| x.is_finite())
}

/// The colour a material's name gives after the word `rgb`: `Plastic rgb 250 250 250`.
fn colour(name: &str) -> Option<[u8; 3]> {
    let words: Vec<&str> = name.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let at = words.iter().position(|w| w.eq_ignore_ascii_case("rgb"))?;
    let part = |k: usize| words.get(at + k)?.parse::<u8>().ok();
    Some([part(1)?, part(2)?, part(3)?])
}

/// What an `OTHER` column holds, from its name and its values, for a parameter the family hasn't: a guess the reply says.
fn guess(name: &str, values: &BTreeSet<&str>) -> Kind {
    let held = || values.iter().filter(|v| !v.is_empty());
    if held().next().is_none() {
        return Kind::Text;
    }
    let material = name.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| w == "material");
    if material || held().all(|v| colour(v).is_some()) {
        Kind::Material
    } else if held().all(|v| matches!(*v, "0" | "1")) {
        Kind::YesNo
    } else if held().all(|v| v.parse::<u32>().is_ok_and(|n| n <= MAX_COUNT && n.to_string() == **v)) {
        Kind::Integer
    } else {
        Kind::Text
    }
}

/// A cell as its parameter's kind holds it; none for an empty cell, which sets nothing.
fn value(kind: Kind, cell: &str, scale: f64) -> Result<Option<Value>, String> {
    if cell.is_empty() {
        return Ok(None);
    }
    Ok(Some(match kind {
        Kind::Text | Kind::Material | Kind::Url => json!(cell),
        Kind::YesNo => match cell.to_lowercase().as_str() {
            "1" | "yes" | "true" => json!(true),
            "0" | "no" | "false" => json!(false),
            _ => return Err(format!("`{cell}` is not yes or no (1 or 0)")),
        },
        Kind::FamilyType => return Err("it names a type of a nested family, which a catalog can't bring".into()),
        // A tenth of a millionth is far under what any size is made to, and keeps 0.1 in a file 0.1 here.
        _ => json!(number(cell).map(|x| (x * scale * 1e7).round() / 1e7).ok_or_else(|| format!("`{cell}` is not a number"))?),
    }))
}

pub(super) fn type_catalog(s: &mut Session, p: &Value) -> R {
    const C: &str = "type_catalog";
    only(C, p, &["path", "family", "category", "kinds", "types", "dry_run"])?;
    let path = string(C, p, "path")?.ok_or_else(|| bad(C, "`path` is required: the type catalog, a .txt file"))?;
    let dry = flag(C, p, "dry_run")?;
    let name = string(C, p, "family")?.unwrap_or_else(|| stem(&path)).trim().to_string();
    let old = s.model.families.get(&name);
    let category = p.get("category").filter(|v| !v.is_null());
    if old.is_some() && category.is_some() {
        return Err(bad(C, format!("`category` is a new family's; `{name}` is in the project already")));
    }
    let kinds: BTreeMap<String, Kind> = match p.get("kinds") {
        None | Some(Value::Null) => BTreeMap::new(),
        Some(v) => serde_json::from_value(v.clone()).map_err(|e| bad(C, format!("`kinds` is {{parameter: kind}}: {e}")))?,
    };
    let chosen: Option<BTreeSet<String>> = match p.get("types") {
        None | Some(Value::Null) => None,
        Some(v) => Some(serde_json::from_value(v.clone()).map_err(|e| bad(C, format!("`types` is a list of names: {e}")))?),
    };

    let rows = read_csv(&decode(&bytes_of(&path).map_err(|e| bad(C, e))?));
    let mut rows = rows.into_iter().filter(|r| r.iter().any(|c| !c.trim().is_empty()));
    let head = rows.next().filter(|h| h.iter().skip(1).any(|c| c.contains("##"))).ok_or_else(|| {
        bad(C, format!("{path} is not a type catalog: its first row should name the columns as `Width##LENGTH##MILLIMETERS`"))
    })?;
    let rows: Vec<Vec<String>> = rows.collect();

    let mut left_out: Vec<String> = Vec::new();
    let mut unread = 0usize;
    let mut leave = |why: String| {
        if left_out.len() < MAX_LEFT_OUT {
            left_out.push(why);
        } else {
            unread += 1;
        }
    };
    let mut family = match (old, category) {
        (Some(f), _) => f.clone(),
        (None, None) => Family { category: Category::Generic, ..Family::default() },
        (None, Some(v)) => {
            let category: Category = serde_json::from_value(v.clone()).map_err(|e| bad(C, format!("`category`: {e}")))?;
            Family { category, ..Family::default() }
        }
    };

    // The columns, each a parameter of the family's: its own, else a new one.
    let mut columns: Vec<Column> = Vec::new();
    let mut renamed: BTreeMap<String, String> = BTreeMap::new();
    for (at, cell) in head.iter().enumerate().skip(1).filter(|(_, c)| !c.trim().is_empty()) {
        let mut parts = cell.split("##");
        let said = parts.next().unwrap_or("").trim().to_string();
        // A Revit parameter's name may hold a `-` or a `.`, which a formula here would read as its own.
        let named = if crate::family::nameable(&said) { Some(said.clone()) } else { crate::import::parameter_name(&said) };
        let Some(column) = named else {
            leave(format!("column {}: its name can't be a parameter's: it should start with a letter", at + 1));
            continue;
        };
        let (kind, unit) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
        if columns.iter().any(|c| c.name == column) {
            leave(format!("column `{column}`: there is one of that name before it"));
            continue;
        }
        match measure(kind, unit) {
            Ok((kind, scale)) => {
                if column != said {
                    renamed.insert(said, column.clone());
                }
                columns.push(Column { at, name: column, kind, scale });
            }
            Err(why) => leave(format!("column `{column}`: {why}")),
        }
    }
    // A column may be named as the file does or as its parameter is.
    let kinds: BTreeMap<String, Kind> = kinds.into_iter().map(|(k, v)| (renamed.get(&k).cloned().unwrap_or(k), v)).collect();
    if let Some(unknown) = kinds.keys().find(|k| !columns.iter().any(|c| c.name == **k)) {
        return Err(bad(C, format!("`kinds` names `{unknown}`, which is no column of {path}")));
    }
    let mut added: Vec<String> = Vec::new();
    let mut guessed: BTreeMap<String, Kind> = BTreeMap::new();
    let mut used: Vec<(Column, Kind)> = Vec::new();
    for column in columns {
        if let Some(own) = family.parameters.iter().find(|q| q.name == column.name) {
            if own.formula.is_some() || own.reporting {
                leave(format!("column `{}`: the family works that parameter out", column.name));
            } else if own.instance {
                leave(format!("column `{}`: it's an instance parameter, which no type sets", column.name));
            } else if own.kind == Kind::FamilyType {
                leave(format!("column `{}`: it names a type of a nested family, which a catalog can't bring", column.name));
            } else {
                let kind = own.kind;
                used.push((column, kind));
            }
            continue;
        }
        let kind = kinds.get(&column.name).copied().or(column.kind).unwrap_or_else(|| {
            let values: BTreeSet<&str> = rows.iter().filter_map(|r| r.get(column.at)).map(|c| c.trim()).collect();
            let kind = guess(&column.name, &values);
            guessed.insert(column.name.clone(), kind);
            kind
        });
        if kind == Kind::FamilyType {
            return Err(bad(C, format!("`kinds`: `{}` can't be a family type, which a catalog can't bring", column.name)));
        }
        if family.parameters.len() >= MAX_PARAMETERS {
            return Err(bad(C, format!("`{name}` would have over {MAX_PARAMETERS} parameters")));
        }
        let value = if kind.text() { json!("") } else { Value::Null };
        family.parameters.push(Parameter { name: column.name.clone(), kind, value, ..Parameter::default() });
        added.push(column.name.clone());
        used.push((column, kind));
    }

    // The types: a row each. A type the family has takes the row's values and keeps its others.
    let mut seen: BTreeMap<&str, &Vec<String>> = BTreeMap::new();
    let (mut new, mut changed) = (0usize, 0usize);
    let mut materials: BTreeSet<String> = BTreeSet::new();
    for (k, row) in rows.iter().enumerate() {
        let ty = row.first().map_or("", |c| c.trim());
        if ty.is_empty() || ty.chars().count() > MAX_TEXT || ty.chars().any(char::is_control) {
            leave(format!("row {}: its type's name must be 1 to {MAX_TEXT} characters", k + 2));
            continue;
        }
        if chosen.as_ref().is_some_and(|c| !c.contains(ty)) {
            continue;
        }
        if let Some(first) = seen.get(ty) {
            let same = if *first == row { "the same" } else { "other" };
            leave(format!("row {}: `{ty}` is in the catalog already, with {same} values", k + 2));
            continue;
        }
        seen.insert(ty, row);
        if !family.types.contains_key(ty) && family.types.len() >= MAX_TYPES {
            return Err(bad(C, format!("`{name}` would have over {MAX_TYPES} types; `types` picks which to load")));
        }
        let before = family.types.get(ty).cloned();
        let mut set = before.clone().unwrap_or_default();
        for (column, kind) in &used {
            let cell = row.get(column.at).map_or("", |c| c.trim());
            let parameter = Parameter { name: column.name.clone(), kind: *kind, ..Parameter::default() };
            let read = value(*kind, cell, column.scale).and_then(|v| match v {
                Some(v) => crate::family::read(&parameter, &v).map(|_| Some(v)),
                None => Ok(None),
            });
            match read {
                Ok(Some(v)) => {
                    if *kind == Kind::Material {
                        materials.insert(cell.to_string());
                    }
                    set.insert(column.name.clone(), v);
                }
                Ok(None) => {}
                Err(why) => leave(format!("row {}, `{}`: {why}", k + 2, column.name)),
            }
        }
        match before {
            None => new += 1,
            Some(b) if b != set => changed += 1,
            Some(_) => {}
        }
        family.types.insert(ty.to_string(), set);
    }
    if let Some(missing) = chosen.iter().flatten().find(|t| !seen.contains_key(t.as_str())) {
        return Err(bad(C, format!("`types` names `{missing}`, which is no type in {path}")));
    }
    if seen.is_empty() {
        return Err(bad(C, format!("{path} holds no types")));
    }
    if unread > 0 {
        left_out.push(format!("and {unread} more"));
    }

    // A material the project hasn't is made: in the colour its name says, else plain grey, for the user to give its own.
    let (coloured, plain): (Vec<String>, Vec<String>) =
        materials.into_iter().filter(|n| !s.model.materials.contains_key(n)).partition(|n| colour(n).is_some());
    let reply = json!({"family": name, "created": old.is_none(), "types_added": new, "types_changed": changed, "types": family.types.len(),
        "parameters_added": added, "renamed": renamed, "guessed_kinds": guessed, "materials_added": coloured, "materials_plain": plain,
        "left_out": left_out, "dry_run": dry});
    if !dry {
        let model = s.model_mut();
        for n in coloured.into_iter().chain(plain) {
            let color = colour(&n).unwrap_or([200; 3]);
            model.materials.insert(n, Material { color, ..Material::default() });
        }
        model.families.insert(name, family);
    }
    Ok(reply)
}
