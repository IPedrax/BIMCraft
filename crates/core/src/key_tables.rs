//! Key tables: a project's own lists of what goes with a word (a use and its area for each person, a finish and its maker). A
//! table is a library entry, its columns and its rows entries too, so each keeps its GUID when renamed. An element picks a row
//! by a project parameter of kind `key`, which holds the row's key and nothing else; what the row says is read from the table
//! whenever it is asked for, as fields of the element's category (`looked_up`), so a value changed in the table is changed
//! everywhere at once.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::commands::{bad, flag, name_param, only, string};
use crate::engine::Session;
use crate::ids::Guid;
use crate::library::{Entry, Kind as LibKind};
use crate::model::{Element, Id, MAX_TEXT, Material, Model, ParameterKind, ProjectParameter};
use crate::parameters::{kind_word, table};

type R = Result<Value, String>;

/// The most tables in a project, columns in a table and rows in one, and rows of all of them together.
pub const MAX_TABLES: usize = 200;
pub const MAX_COLUMNS: usize = 64;
pub const MAX_ROWS: usize = 5_000;
const MAX_ALL_ROWS: usize = 20_000;
/// The most rows an import names as refused.
const MAX_REFUSED: usize = 200;
/// The heading of the keys in a table's file, which no column may take.
const KEY: &str = "Key";
/// The categories no pick is for: what holds its values of parameters otherwise than an element does.
pub const NOT_PICKED: [&str; 2] = ["project", "titleblock"];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Column {
    pub name: String,
    #[serde(default)]
    pub kind: ParameterKind,
}

/// What a row says under each column it says something under, and its place among the rows.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Row {
    #[serde(default)]
    pub at: u32,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeyTable {
    #[serde(default)]
    pub columns: Vec<Column>,
    /// By key.
    #[serde(default)]
    pub rows: BTreeMap<String, Row>,
}

impl KeyTable {
    /// Its rows in the order they are listed.
    pub fn in_order(&self) -> Vec<(&String, &Row)> {
        let mut rows: Vec<_> = self.rows.iter().collect();
        rows.sort_by_key(|(_, r)| r.at);
        rows
    }

    pub fn column(&self, name: &str) -> Option<&Column> {
        self.columns.iter().find(|c| c.name == name)
    }

    /// The row of `key`, made after the others where there is none.
    fn row(&mut self, key: &str) -> &mut Row {
        let at = self.rows.values().map(|r| r.at.saturating_add(1)).max().unwrap_or(0);
        self.rows.entry(key.to_string()).or_insert_with(|| Row { at, values: BTreeMap::new() })
    }

    fn json(&self) -> Value {
        json!({
            "columns": self.columns,
            "rows": self.in_order().into_iter().map(|(k, r)| json!({"key": k, "values": r.values})).collect::<Vec<_>>(),
        })
    }

    fn check(&self) -> Result<(), String> {
        if self.columns.len() > MAX_COLUMNS {
            return Err(format!("it has {} columns; a table has up to {MAX_COLUMNS}", self.columns.len()));
        }
        if self.rows.len() > MAX_ROWS {
            return Err(format!("it has {} rows; a table has up to {MAX_ROWS}", self.rows.len()));
        }
        let mut names = BTreeSet::new();
        for c in &self.columns {
            if !crate::family::nameable(&c.name) {
                return Err(format!(
                    "column `{}`: a name starts with a letter and holds letters, digits, `_` and spaces, up to {MAX_TEXT}",
                    c.name
                ));
            }
            if c.name.eq_ignore_ascii_case(KEY) {
                return Err(format!("no column is called `{}`: the first one is the key's", c.name));
            }
            if !names.insert(c.name.as_str()) {
                return Err(format!("it has two columns `{}`", c.name));
            }
            if c.kind == ParameterKind::Key {
                return Err(format!("column `{}`: a column holds a value, not a pick from another table", c.name));
            }
        }
        for (k, r) in &self.rows {
            if k.trim().is_empty() || k.trim() != k || k.chars().count() > MAX_TEXT || k.contains(['\n', '\r']) {
                return Err(format!("key `{k}`: a key is one line of 1 to {MAX_TEXT} characters, without spaces round it"));
            }
            for (name, v) in &r.values {
                let c = self.column(name).ok_or_else(|| format!("row `{k}`: there's no column `{name}`"))?;
                if !c.kind.holds(v) {
                    return Err(format!("row `{k}`: column `{name}` holds {}, not {v}", kind_word(c.kind)));
                }
            }
        }
        Ok(())
    }
}

/// A field a category has from a table: a column of the table a pick of the category is of.
#[derive(Clone, Copy, Debug)]
pub struct Look<'a> {
    pub pick: &'a str,
    pub parameter: &'a ProjectParameter,
    pub table: &'a str,
    pub column: &'a Column,
}

impl Look<'_> {
    /// What the field is called: the column, where the pick is named as its table is; else with the pick's name in front, so
    /// four picks from one table make four fields.
    pub fn name(&self) -> String {
        named(self.pick, self.table, &self.column.name)
    }
}

fn named(pick: &str, table: &str, column: &str) -> String {
    if pick == table { column.to_string() } else { format!("{pick} {column}") }
}

/// Every field the project's picks make.
pub fn looks(m: &Model) -> impl Iterator<Item = Look<'_>> {
    m.parameters.iter().filter_map(|(pick, parameter)| Some((pick, parameter, parameter.table.as_ref()?))).flat_map(
        |(pick, parameter, name)| {
            let columns = m.key_tables.get(name).map_or(&[][..], |t| &t.columns);
            columns.iter().map(move |column| Look { pick, parameter, table: name, column })
        },
    )
}

/// The fields category `cat` has from tables.
pub fn looked_up<'a>(m: &'a Model, cat: &'a str) -> impl Iterator<Item = Look<'a>> {
    looks(m).filter(move |l| l.parameter.categories.iter().any(|c| c == cat))
}

/// The field `name` category `cat` has from a table, if that is what it is.
pub fn look<'a>(m: &'a Model, cat: &'a str, name: &str) -> Option<Look<'a>> {
    looked_up(m, cat).find(|l| match name.strip_suffix(l.column.name.as_str()) {
        Some("") => l.pick == l.table,
        Some(rest) => l.pick != l.table && rest.strip_suffix(' ') == Some(l.pick),
        None => false,
    })
}

/// What element `e` reads in field `l`: its row's value there, null where it picks none or the row says nothing.
pub fn value(m: &Model, e: &Element, l: &Look<'_>) -> Value {
    crate::parameters::value_of(m, e, l.pick, l.parameter)
        .and_then(Value::as_str)
        .and_then(|key| m.key_tables.get(l.table)?.rows.get(key)?.values.get(&l.column.name))
        // A number typed whole (15) reads as the schedule's own do.
        .map_or(Value::Null, |v| v.as_f64().map_or_else(|| v.clone(), |x| json!(x)))
}

/// What material `x` reads in field `l`.
pub fn material_value<'a>(m: &'a Model, x: &Material, l: &Look<'_>) -> Option<&'a Value> {
    let key = x.parameters.get(l.pick)?.as_str()?;
    m.key_tables.get(l.table)?.rows.get(key)?.values.get(&l.column.name)
}

/// Whether a project has no tables, for a file to leave them out.
pub(crate) fn none(tables: &crate::shared::Shared<BTreeMap<String, KeyTable>>) -> bool {
    tables.is_empty()
}

/// Whether `v` is a row of the table pick `p` is of; true of a parameter that is no pick.
pub(crate) fn picks(m: &Model, p: &ProjectParameter, v: &Value) -> bool {
    picks_row(&m.key_tables, p, v)
}

/// [`picks`], of the tables alone.
pub(crate) fn picks_row(tables: &BTreeMap<String, KeyTable>, p: &ProjectParameter, v: &Value) -> bool {
    let Some(name) = p.table.as_ref().filter(|_| p.kind == ParameterKind::Key) else { return true };
    v.as_str().is_some_and(|k| tables.get(name).is_some_and(|t| t.rows.contains_key(k)))
}

/// Why `v` can't be picked by `p`: with the keys there are.
pub(crate) fn no_row(m: &Model, name: &str, p: &ProjectParameter, v: &Value) -> String {
    let table = p.table.as_deref().unwrap_or_default();
    let keys: Vec<&str> = m.key_tables.get(table).map(|t| t.in_order().into_iter().map(|(k, _)| k.as_str()).collect()).unwrap_or_default();
    let more = keys.len().saturating_sub(30);
    let mut there = keys.into_iter().take(30).collect::<Vec<_>>().join(", ");
    if more > 0 {
        there.push_str(&format!(" and {more} more"));
    }
    let v = v.as_str().map_or_else(|| v.to_string(), |s| format!("`{}`", s.chars().take(80).collect::<String>()));
    format!("`{name}`: {v} isn't a key of table `{table}`; there are: {there}")
}

/// The tables, the picks from them and the fields those make.
pub(crate) fn check(m: &Model) -> Result<(), String> {
    if m.key_tables.len() > MAX_TABLES {
        return Err(format!("the project has {} key tables; it holds up to {MAX_TABLES}", m.key_tables.len()));
    }
    let rows: usize = m.key_tables.values().map(|t| t.rows.len()).sum();
    if rows > MAX_ALL_ROWS {
        return Err(format!("the project's key tables have {rows} rows together; they hold up to {MAX_ALL_ROWS}"));
    }
    for (n, t) in &m.key_tables {
        if !crate::family::nameable(n) {
            return Err(format!(
                "key table `{n}`: a name starts with a letter and holds letters, digits, `_` and spaces, up to {MAX_TEXT}"
            ));
        }
        t.check().map_err(|e| format!("key table `{n}`: {e}"))?;
    }
    for (n, p) in &m.parameters {
        let who = format!("parameter `{n}`");
        match (&p.table, p.kind) {
            (None, ParameterKind::Key) => return Err(format!("{who}: a pick needs the `table` it is from")),
            (None, _) => continue,
            (Some(_), k) if k != ParameterKind::Key => {
                return Err(format!("{who}: only a parameter of kind `key` is of a table"));
            }
            (Some(t), _) if !m.key_tables.contains_key(t) => {
                let there: Vec<&str> = m.key_tables.keys().map(String::as_str).collect();
                return Err(format!("{who}: there's no key table `{t}` (there are: {})", there.join(", ")));
            }
            _ => {}
        }
        if let Some(c) = p.categories.iter().find(|c| NOT_PICKED.contains(&c.as_str())) {
            return Err(format!("{who}: a {c} picks nothing from a table; take {c} off its categories"));
        }
        if let Some(v) = p.type_values.values().find(|v| !picks(m, p, v)) {
            return Err(format!("{who}: {}", no_row(m, n, p, v)));
        }
    }
    clashes(m)
}

/// A name is one field of a category: whether the picks and their tables' columns keep to that.
fn clashes(m: &Model) -> Result<(), String> {
    let mut held: BTreeMap<(&str, String), Look<'_>> = BTreeMap::new();
    for l in looks(m) {
        let name = l.name();
        if !crate::family::nameable(&name) {
            return Err(format!("`{name}`, of table `{}` picked by `{}`, is too long a name for a field", l.table, l.pick));
        }
        for c in &l.parameter.categories {
            let whose = if m.parameters.get(&name).is_some_and(|p| p.categories.contains(c)) {
                Some("a parameter of the project's".to_string())
            } else if crate::schedule::own_field(c, &name) || crate::schedule::worked_out(m, c, &name) {
                Some("a field of their own".to_string())
            } else {
                held.get(&(c.as_str(), name.clone())).map(|o| format!("from table `{}` by `{}`", o.table, o.pick))
            };
            if let Some(whose) = whose {
                return Err(format!(
                    "{c}s already have `{name}`, {whose}; column `{}` of table `{}` needs another name, or its pick `{}` one that isn't the table's",
                    l.column.name, l.table, l.pick
                ));
            }
            held.insert((c.as_str(), name.clone()), l);
        }
        if l.parameter.categories.iter().any(|c| c == "component")
            && let Some((f, _)) = m.families.iter().find(|(_, f)| f.parameters.iter().any(|q| q.name == name))
        {
            return Err(format!("family `{f}` has a parameter `{name}`, which table `{}` would make a field too; rename one", l.table));
        }
    }
    Ok(())
}

/// A field as it was called, for what names it to follow it.
pub(crate) struct Was {
    categories: Vec<String>,
    name: String,
    pick: String,
    table: String,
    column: String,
}

pub(crate) fn as_they_are(m: &Model) -> Vec<Was> {
    looks(m)
        .map(|l| Was {
            categories: l.parameter.categories.clone(),
            name: l.name(),
            pick: l.pick.to_string(),
            table: l.table.to_string(),
            column: l.column.name.clone(),
        })
        .collect()
}

/// What names the fields of `was` names them as they are now: `pick`, `table` and `column` say what each part is called.
pub(crate) fn follow(
    m: &mut Model,
    was: &[Was],
    pick: &dyn Fn(&str) -> String,
    table: &dyn Fn(&str) -> String,
    column: &dyn Fn(&str, &str) -> String,
) {
    let moved: Vec<(Vec<String>, String, String)> = was
        .iter()
        .map(|w| (w.categories.clone(), w.name.clone(), named(&pick(&w.pick), &table(&w.table), &column(&w.table, &w.column))))
        .filter(|(_, old, new)| old != new)
        .collect();
    // By a name nothing has, so two that change places do.
    let between = |i: usize| format!("Field between names {i}");
    for (i, (cats, old, _)) in moved.iter().enumerate() {
        rename_field(m, cats, old, &between(i));
    }
    for (i, (cats, _, new)) in moved.iter().enumerate() {
        rename_field(m, cats, &between(i), new);
    }
}

/// Field `old` of `categories` is `new` now, in what names it: schedules' columns, formulas, filters, sorting, conditional
/// formats and checks, view filters' rules, and tags.
pub(crate) fn rename_field(m: &mut Model, categories: &[String], old: &str, new: &str) {
    let swap = |n: &mut String| {
        if n == old {
            *n = new.to_string();
        }
    };
    for f in m.view_filters.values_mut().filter(|f| f.categories.iter().any(|k| categories.contains(k))) {
        f.rules.iter_mut().for_each(|r| swap(&mut r.field));
    }
    for t in m.tag_types.values_mut().filter(|t| categories.iter().any(|c| c == crate::tag_types::category_of(&t.of))) {
        t.parts.iter_mut().for_each(|p| swap(&mut p.parameter));
    }
    let named: Vec<Id> = m
        .elements
        .iter()
        .filter(|(_, e)| match e {
            Element::Tag(t) => {
                t.label.as_deref() == Some(old) && m.elements.get(t.host).is_some_and(|h| categories.iter().any(|c| c == h.category()))
            }
            Element::Schedule(sc) => categories.contains(&sc.category()),
            _ => false,
        })
        .map(|(id, _)| *id)
        .collect();
    for id in named {
        match m.elements.get_mut(id) {
            Some(Element::Tag(t)) => t.label = Some(new.to_string()),
            Some(Element::Schedule(sc)) => {
                for f in &mut sc.fields {
                    match &mut f.formula {
                        Some(text) => *text = crate::parameters::rename_in_formula(text, old, new),
                        None => swap(&mut f.name),
                    }
                }
                sc.filters.iter_mut().for_each(|f| swap(&mut f.field));
                sc.sort.iter_mut().for_each(|s| swap(&mut s.field));
                sc.conditional.iter_mut().for_each(|c| swap(&mut c.field));
                crate::schedule::check::renamed(sc, old, new);
            }
            _ => {}
        }
    }
    for e in crate::groups::member_elements_mut(m) {
        if let Element::Tag(t) = e
            && t.label.as_deref() == Some(old)
        {
            t.label = Some(new.to_string());
        }
    }
}

/// What names field `name` of `categories`, said: `schedule `Rooms``.
fn users(m: &Model, categories: &[String], name: &str) -> Vec<String> {
    let mut out: Vec<String> = m
        .view_filters
        .iter()
        .filter(|(_, f)| f.categories.iter().any(|k| categories.contains(k)) && f.rules.iter().any(|r| r.field == name))
        .map(|(n, _)| format!("view filter `{n}`"))
        .collect();
    let types = m.tag_types.iter().filter(|(_, t)| categories.iter().any(|c| c == crate::tag_types::category_of(&t.of)) && t.reads(name));
    out.extend(types.map(|(n, _)| format!("tag type `{n}`")));
    let mut tags = 0;
    for e in m.elements.values() {
        match e {
            Element::Schedule(sc) if categories.contains(&sc.category()) => {
                let used =
                    sc.fields.iter().any(|f| f.formula.as_ref().map_or(f.name == name, |t| crate::parameters::formula_names(t, name)))
                        || sc.filters.iter().any(|f| f.field == name)
                        || sc.sort.iter().any(|s| s.field == name)
                        || sc.conditional.iter().any(|c| c.field == name)
                        || sc.checks.iter().any(|c| c.reads(name));
                if used {
                    out.push(format!("schedule `{}`", if sc.name.is_empty() { sc.category() } else { sc.name.clone() }));
                }
            }
            Element::Tag(t)
                if t.label.as_deref() == Some(name)
                    && m.elements.get(t.host).is_some_and(|h| categories.iter().any(|c| c == h.category())) =>
            {
                tags += 1;
            }
            _ => {}
        }
    }
    if tags > 0 {
        out.push(format!("{tags} tag{}", if tags == 1 { "" } else { "s" }));
    }
    out
}

/// The picks from `table`: each parameter's name.
pub fn picks_of(m: &Model, table: &str) -> Vec<String> {
    m.parameters.iter().filter(|(_, p)| p.table.as_deref() == Some(table)).map(|(n, _)| n.clone()).collect()
}

/// Whether `e`'s value of `name` is its family's, not the project parameter's of that name.
fn family_holds(m: &Model, e: &Element, name: &str) -> bool {
    e.family().and_then(|(f, _)| m.families.get(f)).is_some_and(|f| f.parameters.iter().any(|q| q.name == name))
}

/// How many elements, types and materials pick each row of `table`, the rows none picks left out.
pub fn used(m: &Model, table: &str) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    for pick in picks_of(m, table) {
        let Some(p) = m.parameters.get(&pick) else { continue };
        let types = p.type_values.values().filter_map(Value::as_str);
        let elements = m.elements.values().filter_map(|e| {
            let key = e.params()?.get(&pick)?.as_str()?;
            (!family_holds(m, e, &pick)).then_some(key)
        });
        let materials = m.materials.values().filter_map(|x| x.parameters.get(&pick)?.as_str());
        for key in types.chain(elements).chain(materials) {
            *out.entry(key.to_string()).or_insert(0) += 1;
        }
    }
    if crate::keynotes::listed_in(m, table) {
        for (_, note) in crate::keynotes::on_places(m) {
            *out.entry(note.key.clone()).or_insert(0) += 1;
        }
    }
    out
}

/// What `text`, typed or pasted, says as a value of `kind` in the project's units; none where it isn't one.
pub fn read(m: &Model, kind: ParameterKind, text: &str) -> Option<Value> {
    cell(m, kind, None, text, false)
}

/// The elements that pick `key` of `table`, by a value of their own or of their type.
pub fn picking(m: &Model, table: &str, key: &str) -> Vec<Id> {
    let picks: Vec<(&String, &ProjectParameter)> = m.parameters.iter().filter(|(_, p)| p.table.as_deref() == Some(table)).collect();
    let picked = |e: &Element| {
        picks
            .iter()
            .any(|(pick, p)| crate::parameters::value_of(m, e, pick, p).and_then(Value::as_str) == Some(key) && !family_holds(m, e, pick))
    };
    let noted = crate::keynotes::listed_in(m, table);
    let says = |e: &Element| noted && matches!(e, Element::Tag(crate::model::Tag { note: Some(n), .. }) if n.key == key);
    m.elements.iter().filter(|(_, e)| picked(e) || says(e)).map(|(id, _)| *id).collect()
}

/// Who picks `key` of `table`: how many of each category, a type counted as one.
pub fn pickers(m: &Model, table: &str, key: &str) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    for pick in picks_of(m, table) {
        let Some(p) = m.parameters.get(&pick) else { continue };
        let types = p.type_values.values().filter(|v| v.as_str() == Some(key)).count();
        if types > 0 {
            *out.entry("type".to_string()).or_insert(0) += types;
        }
        let materials = m.materials.values().filter(|x| x.parameters.get(&pick).and_then(Value::as_str) == Some(key)).count();
        if materials > 0 {
            *out.entry(crate::materials::CATEGORY.to_string()).or_insert(0) += materials;
        }
        for e in m.elements.values() {
            if e.params().and_then(|ps| ps.get(&pick)).and_then(Value::as_str) == Some(key) && !family_holds(m, e, &pick) {
                *out.entry(e.category().to_string()).or_insert(0) += 1;
            }
        }
    }
    if crate::keynotes::listed_in(m, table) {
        let notes = crate::keynotes::on_places(m).filter(|(_, n)| n.key == key).count();
        if notes > 0 {
            *out.entry("tag".to_string()).or_insert(0) += notes;
        }
    }
    out
}

/// Each pick of `table` of a key `to` names, given what it says instead: another key, or none. A note on a place given none has nothing
/// left to say, and goes.
fn swap_picks(m: &mut Model, table: &str, to: &BTreeMap<String, Option<String>>) {
    if to.is_empty() {
        return;
    }
    fn put(params: &mut BTreeMap<String, Value>, pick: &str, to: &BTreeMap<String, Option<String>>) {
        match params.get(pick).and_then(Value::as_str).and_then(|k| to.get(k)) {
            Some(Some(new)) => {
                params.insert(pick.to_string(), Value::String(new.clone()));
            }
            Some(None) => {
                params.remove(pick);
            }
            None => {}
        }
    }
    if crate::keynotes::listed_in(m, table) {
        let notes: Vec<(Id, Option<String>)> =
            crate::keynotes::on_places(m).filter_map(|(id, n)| Some((id, to.get(&n.key)?.clone()))).collect();
        for (id, new) in notes {
            let Some(new) = new else {
                m.elements.remove(id);
                continue;
            };
            if let Some(Element::Tag(t)) = m.elements.get_mut(id) {
                t.note.iter_mut().for_each(|n| n.key.clone_from(&new));
            }
        }
    }
    for pick in picks_of(m, table) {
        let held: Vec<Id> = m
            .elements
            .iter()
            .filter(|(_, e)| {
                e.params().and_then(|ps| ps.get(&pick)).and_then(Value::as_str).is_some_and(|k| to.contains_key(k))
                    && !family_holds(m, e, &pick)
            })
            .map(|(id, _)| *id)
            .collect();
        for id in held {
            if let Some(params) = m.elements.get_mut(id).and_then(Element::params_mut) {
                put(params, &pick, to);
            }
        }
        m.materials.values_mut().for_each(|x| put(&mut x.parameters, &pick, to));
        let families = m.families.clone();
        for e in crate::groups::member_elements_mut(m) {
            let theirs = e.family().and_then(|(f, _)| families.get(f)).is_some_and(|f| f.parameters.iter().any(|q| q.name == pick));
            if !theirs && let Some(params) = e.params_mut() {
                put(params, &pick, to);
            }
        }
        if let Some(p) = m.parameters.get_mut(&pick) {
            p.type_values.retain(|_, v| !matches!(v.as_str().and_then(|k| to.get(k)), Some(None)));
            for v in p.type_values.values_mut() {
                if let Some(Some(new)) = v.as_str().and_then(|k| to.get(k)) {
                    *v = Value::String(new.clone());
                }
            }
        }
    }
}

impl Model {
    /// Each pick's value as `row` makes it of the table and what it says: a key's GUID in a file, and back.
    pub(crate) fn rekey_picks(&mut self, row: &dyn Fn(&str, &str) -> Option<String>) {
        let tables: BTreeMap<String, String> = self.parameters.iter().filter_map(|(n, p)| Some((n.clone(), p.table.clone()?))).collect();
        for (pick, table) in tables {
            let held: Vec<(Id, String)> = self
                .elements
                .iter()
                .filter(|(_, e)| !family_holds(self, e, &pick))
                .filter_map(|(id, e)| Some((*id, row(&table, e.params()?.get(&pick)?.as_str()?)?)))
                .collect();
            for (id, v) in held {
                if let Some(params) = self.elements.get_mut(id).and_then(Element::params_mut) {
                    params.insert(pick.clone(), Value::String(v));
                }
            }
            for x in self.materials.values_mut() {
                if let Some(v) = x.parameters.get_mut(&pick)
                    && let Some(new) = v.as_str().and_then(|k| row(&table, k))
                {
                    *v = Value::String(new);
                }
            }
            if let Some(p) = self.parameters.get_mut(&pick) {
                for v in p.type_values.values_mut() {
                    if let Some(new) = v.as_str().and_then(|k| row(&table, k)) {
                        *v = Value::String(new);
                    }
                }
            }
        }
        let Some(table) = crate::keynotes::list(self).map(|(n, _)| n.clone()) else { return };
        let notes: Vec<(Id, String)> = crate::keynotes::on_places(self).filter_map(|(id, n)| Some((id, row(&table, &n.key)?))).collect();
        for (id, new) in notes {
            if let Some(Element::Tag(t)) = self.elements.get_mut(id) {
                t.note.iter_mut().for_each(|n| n.key.clone_from(&new));
            }
        }
    }
}

/// What table `name` of `from` is called in `to`, by its GUID, or would be.
pub(crate) fn goes_by(to: &Model, from: &Model, name: &str) -> String {
    let known =
        from.library.guid(&LibKind::KeyTable, name).and_then(|g| to.library.by_guid(g)).filter(|(_, e)| e.kind == LibKind::KeyTable);
    known.map_or_else(|| name.to_string(), |(_, e)| e.name.clone())
}

/// Table `name` of `from`, for `to`: the one of its GUID or, else, of its name there, given the columns and the rows of `keys`
/// (none, all) it hasn't; or a new one, whole; or `into`, one there is. What it is called there, and in `said` what came and
/// which rows say something else there than in `from`.
pub(crate) fn bring(
    to: &mut Model,
    from: &Model,
    name: &str,
    keys: Option<&BTreeSet<String>>,
    into: Option<&str>,
    coming: &[(String, ProjectParameter)],
    said: &mut Vec<String>,
) -> Result<Option<String>, String> {
    let Some(theirs) = from.key_tables.get(name) else { return Ok(None) };
    let guid = from.library.guid(&LibKind::KeyTable, name);
    let here = into.map(String::from).unwrap_or_else(|| goes_by(to, from, name));
    let mut new: Vec<(LibKind, String, Option<Guid>)> = Vec::new();
    let entry = |kind: LibKind, part: &str| {
        let g = from.library.guid(&kind, &format!("{name}: {part}"));
        (kind, format!("{here}: {part}"), g)
    };
    let rows = |n: &[String]| format!("row{} {}", if n.len() == 1 { "" } else { "s" }, n.join(", "));
    let there = to.key_tables.get(&here).cloned();
    let is_new = there.is_none();
    let was = there.unwrap_or_default();
    let wanted = |k: &String| is_new || keys.is_none_or(|keys| keys.contains(k));
    // Its columns come first, for the rows to say something under them. One that would clash with a field here stays out, as
    // the picks to come will have it.
    let (mut columns, mut left) = (Vec::new(), Vec::new());
    let mut lacking = Vec::new();
    for c in theirs.columns.iter().filter(|_| theirs.rows.is_empty() || theirs.rows.keys().any(wanted)) {
        match was.column(&c.name) {
            Some(ours) if ours.kind != c.kind => left.push(c.name.clone()),
            Some(_) => {}
            None => lacking.push(c.clone()),
        }
    }
    let picks: Vec<(String, Option<ProjectParameter>)> = if lacking.is_empty() {
        Vec::new()
    } else {
        coming.iter().map(|(n, p)| (n.clone(), to.parameters.insert(n.clone(), p.clone()))).collect()
    };
    let before = was.columns.len();
    let ours = to.key_tables.entry(here.clone()).or_default();
    ours.columns.extend(lacking.iter().cloned());
    if ours.columns.len() > MAX_COLUMNS || clashes(to).is_err() {
        // One by one, for those that don't clash.
        to.key_tables.entry(here.clone()).or_default().columns.truncate(before);
        for c in &lacking {
            let ours = to.key_tables.entry(here.clone()).or_default();
            ours.columns.push(c.clone());
            if ours.columns.len() > MAX_COLUMNS || clashes(to).is_err() {
                to.key_tables.entry(here.clone()).or_default().columns.pop();
                left.push(c.name.clone());
            } else {
                columns.push(c.name.clone());
            }
        }
    } else {
        columns.extend(lacking.iter().map(|c| c.name.clone()));
    }
    // The picks as they were: who brings the table brings them.
    for (n, p) in picks.into_iter().rev() {
        match p {
            Some(p) => to.parameters.insert(n, p),
            None => to.parameters.remove(&n),
        };
    }
    if is_new {
        new.push((LibKind::KeyTable, here.clone(), guid));
    }
    new.extend(columns.iter().map(|c| entry(LibKind::KeyColumn, c)));
    {
        let same = |c: &str| was.column(c).is_some_and(|ours| theirs.column(c).is_some_and(|c| c.kind == ours.kind));
        let ours = to.key_tables.entry(here.clone()).or_default();
        let (mut added, mut kept) = (Vec::new(), Vec::new());
        for (k, r) in theirs.in_order() {
            let there = was.rows.get(k);
            if there.is_none() && !wanted(k) {
                continue;
            }
            // A row that's here keeps what it says; under a column that wasn't, it says what the file does.
            if let Some(there) = there {
                if wanted(k) && theirs.columns.iter().any(|c| same(&c.name) && there.values.get(&c.name) != r.values.get(&c.name)) {
                    kept.push(k.clone());
                }
            } else {
                added.push(k.clone());
                new.push(entry(LibKind::KeyRow, k));
            }
            let brought = r.values.iter().filter(|(c, _)| columns.contains(c) || (there.is_none() && same(c)));
            ours.row(k).values.extend(brought.map(|(c, v)| (c.clone(), v.clone())));
        }
        let named = |n: &[String]| format!("column{} {}", if n.len() == 1 { "" } else { "s" }, n.join(", "));
        let mut parts = Vec::new();
        if is_new {
            parts.push(format!("{} row{}", added.len(), if added.len() == 1 { "" } else { "s" }));
        } else {
            if !columns.is_empty() {
                parts.push(format!("{} added", named(&columns)));
            }
            if !added.is_empty() {
                parts.push(format!("{} added", rows(&added)));
            }
        }
        if !kept.is_empty() {
            parts.push(format!("{} kept as it is here, with other values than in the file", rows(&kept)));
        }
        if !left.is_empty() {
            parts.push(format!("{} left out: the name is taken here, or holds another kind of value", named(&left)));
        }
        if !parts.is_empty() {
            said.push(format!("{}: {here} ({})", LibKind::KeyTable.label(), parts.join("; ")));
        }
    }
    // Under the GUIDs they had, where those are free.
    for (kind, name, guid) in new {
        if let Some(guid) = guid.filter(|g| to.library.by_guid(*g).is_none())
            && to.library.id(&kind, &name).is_none()
        {
            let id = to.fresh_library_id();
            to.library.insert(id, Entry { kind, name, guid })?;
        }
    }
    Ok(Some(here))
}

fn list_of(c: &str, p: &Value, key: &str) -> Result<Vec<String>, String> {
    match p.get(key).filter(|v| !v.is_null()) {
        None => Ok(Vec::new()),
        Some(Value::String(s)) => Ok(vec![s.clone()]),
        Some(v) => serde_json::from_value(v.clone()).map_err(|_| bad(c, format!("`{key}` is a list of names, not {v}"))),
    }
}

fn renames_of(c: &str, p: &Value, key: &str) -> Result<BTreeMap<String, String>, String> {
    let Some(v) = p.get(key).filter(|v| !v.is_null()) else { return Ok(BTreeMap::new()) };
    let map: BTreeMap<String, String> =
        serde_json::from_value(v.clone()).map_err(|_| bad(c, format!("`{key}` is {{old name: new name}}, not {v}")))?;
    Ok(map.into_iter().map(|(a, b)| (a, b.trim().to_string())).filter(|(a, b)| a != b).collect())
}

/// `map`'s keys renamed as `to` says, at once, so two may change places; an error where one isn't there or two end as one.
fn rename_keys<T>(map: &mut BTreeMap<String, T>, to: &BTreeMap<String, String>, what: &str) -> Result<(), String> {
    let mut moved = Vec::new();
    for (old, new) in to {
        moved.push((new.clone(), map.remove(old).ok_or_else(|| format!("there's no {what} `{old}`"))?));
    }
    for (new, v) in moved {
        if map.contains_key(&new) {
            return Err(format!("there's a {what} `{new}` already"));
        }
        map.insert(new, v);
    }
    Ok(())
}

/// Library entries of `kind` in `table`, renamed as `to` says at once.
fn rename_entries(m: &mut Model, kind: &LibKind, table: &str, to: &BTreeMap<String, String>) {
    let between = |i: usize| format!("{table}: \u{1}{i}");
    for (i, old) in to.keys().enumerate() {
        m.library.renamed(kind, &format!("{table}: {old}"), &between(i));
    }
    for (i, new) in to.values().enumerate() {
        m.library.renamed(kind, &between(i), &format!("{table}: {new}"));
    }
}

pub(crate) fn key_table(s: &mut Session, p: &Value) -> R {
    let c = "key_table";
    only(
        c,
        p,
        &[
            "name",
            "columns",
            "rows",
            "remove_rows",
            "replace",
            "remove_columns",
            "rename_rows",
            "rename_columns",
            "column_order",
            "rename",
            "delete",
        ],
    )?;
    let Some(name) = name_param(c, p, "name")? else {
        let m = &s.model;
        let tables: Vec<Value> = m
            .key_tables
            .iter()
            .map(|(n, t)| {
                let mut v = t.json();
                v["name"] = json!(n);
                v["id"] = json!(m.library.id(&LibKind::KeyTable, n));
                v["picks"] = json!(picks_of(m, n));
                v
            })
            .collect();
        return Ok(json!({"tables": tables}));
    };
    let m = s.model_mut();
    if flag(c, p, "delete")? {
        if !m.key_tables.contains_key(&name) {
            return Err(bad(c, format!("there's no key table `{name}`")));
        }
        let picks = picks_of(m, &name);
        if !picks.is_empty() {
            return Err(bad(c, format!("table `{name}` is picked from by `{}`: delete that parameter first", picks.join("`, `"))));
        }
        m.key_tables.remove(&name);
        return Ok(json!({"deleted": name}));
    }
    let was = as_they_are(m);
    let keynotes = crate::keynotes::list(m).is_some_and(|(n, _)| *n == name);
    let mut t = m.key_tables.get(&name).cloned().unwrap_or_default();
    // Renamed first, so the rest of the command says things by their new names.
    let keys = renames_of(c, p, "rename_rows")?;
    rename_keys(&mut t.rows, &keys, "row").map_err(|e| bad(c, e))?;
    let columns = renames_of(c, p, "rename_columns")?;
    if let Some(old) = columns.keys().find(|old| t.column(old).is_none()) {
        return Err(bad(c, format!("there's no column `{old}`")));
    }
    for column in &mut t.columns {
        if let Some(new) = columns.get(&column.name) {
            column.name = new.clone();
        }
    }
    for r in t.rows.values_mut() {
        let here: BTreeMap<String, String> =
            columns.iter().filter(|(old, _)| r.values.contains_key(*old)).map(|(a, b)| (a.clone(), b.clone())).collect();
        rename_keys(&mut r.values, &here, "column").map_err(|e| bad(c, e))?;
    }
    for column in list_of(c, p, "remove_columns")? {
        if t.column(&column).is_none() {
            return Err(bad(c, format!("there's no column `{column}`")));
        }
        let old = columns.iter().find(|(_, new)| **new == column).map_or(column.as_str(), |(old, _)| old.as_str());
        if keynotes && let Some(n) = crate::keynotes::reader(m, old) {
            return Err(bad(c, format!("column `{column}` is said by tag type `{n}`; take it out of there first")));
        }
        for w in was.iter().filter(|w| w.table == name && w.column == old) {
            let by = users(m, &w.categories, &w.name);
            if !by.is_empty() {
                let more = by.len().saturating_sub(5);
                let mut said = by.into_iter().take(5).collect::<Vec<_>>().join(", ");
                if more > 0 {
                    said.push_str(&format!(" and {more} more"));
                }
                return Err(bad(c, format!("column `{column}` is read as `{}` by {said}; take it out of there first", w.name)));
            }
        }
        t.columns.retain(|x| x.name != column);
        t.rows.values_mut().for_each(|r| {
            r.values.remove(&column);
        });
    }
    if let Some(v) = p.get("columns").filter(|v| !v.is_null()) {
        let list: Vec<Column> = serde_json::from_value(v.clone())
            .map_err(|e| bad(c, format!("`columns` is [{{name, kind?: text|number|integer|length|area|volume|angle|yesno}}]: {e}")))?;
        for new in list {
            match t.columns.iter_mut().find(|x| x.name == new.name) {
                Some(x) => x.kind = new.kind,
                None => t.columns.push(new),
            }
        }
        // A kind changed keeps the values that read as it.
        for (k, r) in &t.rows {
            for (n, v) in &r.values {
                if let Some(x) = t.columns.iter().find(|x| x.name == *n)
                    && !x.kind.holds(v)
                {
                    return Err(bad(c, format!("column `{n}` can't hold {}: row `{k}` says {v}", kind_word(x.kind))));
                }
            }
        }
    }
    // The list of keynotes has its notes' column from the start, for its first rows to say something in.
    if name == crate::keynotes::TABLE && t.columns.is_empty() && !m.key_tables.contains_key(&name) {
        t.columns.push(crate::keynotes::text());
    }
    // Those named first, in that order; the others after them as they were.
    let order = list_of(c, p, "column_order")?;
    if let Some(none) = order.iter().find(|n| t.column(n).is_none()) {
        return Err(bad(c, format!("`column_order`: there's no column `{none}`")));
    }
    t.columns.sort_by_key(|x| order.iter().position(|n| *n == x.name).unwrap_or(order.len()));
    let mut gone = BTreeMap::new();
    let removed = list_of(c, p, "remove_rows")?;
    let replace = match p.get("replace") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(Value::String(k)) => Some(Some(k.trim().to_string())),
        Some(v) => return Err(bad(c, format!("`replace` is a key, or null to leave the picks blank, not {v}"))),
    };
    if replace.is_some() && removed.is_empty() {
        return Err(bad(c, "`replace` says what picks of `remove_rows` become; give the rows to remove"));
    }
    for key in &removed {
        if t.rows.remove(key).is_none() {
            return Err(bad(c, format!("there's no row `{key}`")));
        }
        let old = keys.iter().find(|(_, new)| *new == key).map_or(key, |(old, _)| old);
        match &replace {
            Some(to) => {
                gone.insert(old.clone(), to.clone());
            }
            None => {
                let by = pickers(m, &name, old);
                if !by.is_empty() {
                    let said: Vec<String> = by.iter().map(|(cat, n)| format!("{n} {cat}{}", if *n == 1 { "" } else { "s" })).collect();
                    let is = if by.values().sum::<usize>() == 1 { "is" } else { "are" };
                    return Err(bad(
                        c,
                        format!(
                            "{} {is} `{key}`: give `replace` another key for them, or null to leave them blank and delete the notes on places that say it",
                            said.join(", ")
                        ),
                    ));
                }
            }
        }
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Given {
        key: String,
        #[serde(default)]
        values: BTreeMap<String, Value>,
        /// The row it is put in front of.
        #[serde(default)]
        before: Option<String>,
    }
    if let Some(v) = p.get("rows").filter(|v| !v.is_null()) {
        let list: Vec<Given> = serde_json::from_value(v.clone())
            .map_err(|e| bad(c, format!("`rows` is [{{key, values?: {{column: value | null}}, before?: key}}]: {e}")))?;
        let mut at = t.rows.values().map(|r| r.at.saturating_add(1)).max().unwrap_or(0);
        let mut moved = Vec::new();
        let mut seen = BTreeSet::new();
        for given in list {
            let key = given.key.trim().to_string();
            if !seen.insert(key.clone()) {
                return Err(bad(c, format!("row `{key}` is given twice")));
            }
            if let Some(before) = given.before {
                moved.push((key, before));
            }
            let row = t.rows.entry(given.key.trim().to_string()).or_insert_with(|| {
                at = at.saturating_add(1);
                Row { at: at - 1, values: BTreeMap::new() }
            });
            for (n, v) in given.values {
                if v.is_null() {
                    row.values.remove(&n);
                } else {
                    row.values.insert(n, v);
                }
            }
        }
        if !moved.is_empty() {
            let mut order: Vec<String> = t.in_order().into_iter().map(|(k, _)| k.clone()).collect();
            for (key, before) in moved.into_iter().filter(|(key, before)| key != before) {
                order.retain(|k| *k != key);
                let to = order.iter().position(|k| *k == before);
                let to = to.ok_or_else(|| bad(c, format!("row `{key}`: there's no row `{before}` for it to stand before")))?;
                order.insert(to, key);
            }
            for (at, key) in (0..).zip(&order) {
                if let Some(row) = t.rows.get_mut(key) {
                    row.at = at;
                }
            }
        }
    }
    if let Some(Some(to)) = &replace
        && !t.rows.contains_key(to)
    {
        return Err(bad(c, format!("`replace`: table `{name}` has no key `{to}`")));
    }
    t.check().map_err(|e| bad(c, format!("table `{name}`: {e}")))?;
    let is_new = m.key_tables.insert(name.clone(), t.clone()).is_none();
    if is_new {
        crate::keynotes::made(m, &name)?;
        t = m.key_tables.get(&name).cloned().unwrap_or(t);
    }
    // What picks the rows and reads the columns goes on as they are called now.
    let mut to: BTreeMap<String, Option<String>> = keys.iter().map(|(a, b)| (a.clone(), Some(b.clone()))).collect();
    to.extend(gone);
    let notes_gone: Vec<Id> = if crate::keynotes::listed_in(m, &name) {
        crate::keynotes::on_places(m).filter(|(_, n)| matches!(to.get(&n.key), Some(None))).map(|(id, _)| id).collect()
    } else {
        Vec::new()
    };
    swap_picks(m, &name, &to);
    rename_entries(m, &LibKind::KeyRow, &name, &keys);
    rename_entries(m, &LibKind::KeyColumn, &name, &columns);
    let new = match name_param(c, p, "rename")?.filter(|to| *to != name) {
        Some(to) => {
            if m.key_tables.contains_key(&to) {
                return Err(bad(c, format!("there's a key table `{to}` already")));
            }
            m.key_tables.remove(&name);
            m.key_tables.insert(to.clone(), t.clone());
            m.library.key_table_renamed(&name, &to);
            for q in m.parameters.values_mut().filter(|q| q.table.as_deref() == Some(name.as_str())) {
                q.table = Some(to.clone());
            }
            to
        }
        None => name.clone(),
    };
    let table = |t: &str| if t == name { new.clone() } else { t.to_string() };
    let column = |t: &str, c: &str| if t == name { columns.get(c).cloned().unwrap_or_else(|| c.to_string()) } else { c.to_string() };
    follow(m, &was, &|pick| pick.to_string(), &table, &column);
    if keynotes {
        crate::keynotes::columns_renamed(m, &columns);
    }
    // A pick named as its table is one thing with it: it is renamed with it, so its columns stay called what they were.
    let along = new != name && m.parameters.get(&name).is_some_and(|q| q.table.as_deref() == Some(new.as_str()));
    let mut renamed = None;
    if along {
        if m.parameters.contains_key(&new) {
            renamed =
                Some(json!({"pick_kept": name, "why": format!("there's a parameter `{new}` already; its fields are now `{name} …`")}));
        } else {
            crate::commands::parameter(s, &json!({"name": name, "rename": new}))
                .map_err(|e| bad(c, format!("its pick `{name}` can't be renamed with it: {e}")))?;
            renamed = Some(json!({"pick": name, "to": new}));
        }
    }
    let mut out = t.json();
    out["name"] = json!(new);
    out["picks"] = json!(picks_of(&s.model, &new));
    if let Some(renamed) = renamed {
        out["renamed"] = renamed;
    }
    if !notes_gone.is_empty() {
        out["notes_deleted"] = json!(notes_gone);
    }
    if crate::keynotes::listed_in(&s.model, &new)
        && let Some(why) = crate::keynotes::in_the_way(&s.model)
    {
        out["warning"] = json!(why);
    }
    Ok(out)
}

/// A column's heading in a file, with the unit its values are written in there, and how many mm or m² that is.
fn heading(m: &Model, c: &Column) -> (String, f64) {
    match c.kind {
        ParameterKind::Length => {
            let (mm, unit) = m.units.counted();
            (format!("{} ({unit})", c.name), mm)
        }
        ParameterKind::Area => {
            let (shown, unit) = m.display.area(m.units, 1e6);
            (format!("{} ({unit})", c.name), 1.0 / shown)
        }
        ParameterKind::Volume => {
            let (shown, unit) = m.display.volume(m.units, 1e9);
            (format!("{} ({unit})", c.name), 1.0 / shown)
        }
        _ => (c.name.clone(), 1.0),
    }
}

/// `x` to the billionth, so a unit there and back comes out as it was written.
fn settled(x: f64) -> f64 {
    let r = (x * 1e9).round() / 1e9;
    if r.is_finite() { r } else { x }
}

pub(crate) fn export(s: &mut Session, p: &Value) -> R {
    use crate::xlsx::Cell;
    let c = "key_table_export";
    only(c, p, &["name", "path"])?;
    let name = name_param(c, p, "name")?.ok_or_else(|| bad(c, "`name` is required: the key table"))?;
    let path = string(c, p, "path")?.ok_or_else(|| bad(c, "`path` is required, ending .csv or .xlsx"))?;
    let m = &s.model;
    let t = m.key_tables.get(&name).ok_or_else(|| bad(c, format!("there's no key table `{name}`")))?;
    let columns: Vec<(String, f64)> = t.columns.iter().map(|x| heading(m, x)).collect();
    let headings: Vec<String> = std::iter::once(KEY.to_string()).chain(columns.iter().map(|(h, _)| h.clone())).collect();
    let rows: Vec<Vec<Cell>> = t
        .in_order()
        .into_iter()
        .map(|(k, r)| {
            let cells = t.columns.iter().zip(&columns).map(|(x, (_, per))| match r.values.get(&x.name) {
                Some(Value::String(t)) => Cell::Text(t.clone()),
                Some(Value::Bool(b)) => Cell::Text(if *b { "Yes" } else { "No" }.to_string()),
                Some(v) => v.as_f64().map_or(Cell::Empty, |x| Cell::Number(settled(x / per))),
                None => Cell::Empty,
            });
            std::iter::once(Cell::Text(k.clone())).chain(cells).collect()
        })
        .collect();
    let lower = path.to_lowercase();
    let bytes = if lower.ends_with(".xlsx") {
        crate::xlsx::workbook(&name, &headings, &rows)
    } else if lower.ends_with(".csv") {
        let text = |s: &str| {
            let s = if s.starts_with(['=', '+', '-', '@', '\t', '\r']) { format!("'{s}") } else { s.to_string() };
            if s.contains([',', ';', '"', '\n', '\r']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s }
        };
        let mut out = headings.iter().map(|h| text(h)).collect::<Vec<_>>().join(",");
        out.push('\n');
        for row in &rows {
            let cells: Vec<String> = row
                .iter()
                .map(|x| match x {
                    Cell::Text(t) => text(t),
                    Cell::Number(x) => x.to_string(),
                    Cell::Empty => String::new(),
                })
                .collect();
            out.push_str(&cells.join(","));
            out.push('\n');
        }
        out.into_bytes()
    } else {
        return Err(bad(c, format!("{path}: a path ending .csv or .xlsx")));
    };
    std::fs::write(&path, bytes).map_err(|e| bad(c, format!("{path}: {e}")))?;
    Ok(json!({"path": path, "rows": rows.len(), "columns": headings}))
}

/// A number a spreadsheet wrote: with a comma for the point (`decimal`), or commas between its thousands.
fn number(text: &str, decimal: bool) -> Option<f64> {
    let t = text.trim();
    let t = if decimal {
        t.replace(',', ".")
    } else if t.contains(',') {
        let whole = t.split('.').next().unwrap_or(t).trim_start_matches(['-', '+']);
        let mut groups = whole.split(',');
        let first = groups.next().is_some_and(|g| (1..=3).contains(&g.len()));
        if !first || groups.any(|g| g.len() != 3) || t.split('.').skip(1).any(|f| f.contains(',')) {
            return None;
        }
        t.replace(',', "")
    } else {
        t.to_string()
    };
    t.parse::<f64>().ok().filter(|x| x.is_finite())
}

/// A heading's name and the unit in parentheses after it, where it has one: how many mm (or m², m³) it is.
fn unit_of(heading: &str) -> (&str, Option<(ParameterKind, f64)>) {
    let whole = (heading.trim(), None);
    let Some((name, unit)) = heading.trim().strip_suffix(')').and_then(|h| h.rsplit_once('(')) else { return whole };
    let unit = unit.trim();
    let length = [("mm", 1.0), ("cm", 10.0), ("m", 1000.0), ("in", 25.4), ("ft", 304.8)];
    if let Some((_, mm)) = length.iter().find(|(u, _)| *u == unit) {
        return (name.trim(), Some((ParameterKind::Length, *mm)));
    }
    let squared = unit.replace("sq ", "").replace("sf", "ft²").replace("ft2", "ft²").replace("m2", "m²").replace("in2", "in²");
    if let Some(u) = crate::units::AreaUnit::ALL.into_iter().find(|u| u.symbol() == squared || u.symbol() == unit) {
        return (name.trim(), Some((ParameterKind::Area, 1.0 / u.convert(1e6).0)));
    }
    if let Some(u) = crate::units::VolumeUnit::from_symbol(unit) {
        return (name.trim(), Some((ParameterKind::Volume, 1.0 / u.convert(1e9).0)));
    }
    whole
}

/// An area or a volume written with its unit, "60 SF" or "5.5 m²": the number, and how many m² or m³ one of the unit is.
fn measured(kind: ParameterKind, text: &str) -> Option<(&str, f64)> {
    let at = text.find(|c: char| c.is_alphabetic())?;
    let (number, unit) = text.split_at(at);
    let unit = unit.to_lowercase().replace(['.', ' '], "").replace('²', "2").replace('³', "3");
    let unit = match unit.as_str() {
        "sf" | "sqft" | "squarefeet" | "squarefoot" => "ft2",
        "sqin" => "in2",
        "sqm" => "m2",
        "cf" | "cuft" | "cubicfeet" | "cubicfoot" => "ft3",
        other => other,
    };
    let per = match kind {
        ParameterKind::Area => 1.0 / crate::units::AreaUnit::from_name(unit)?.convert(1e6).0,
        ParameterKind::Volume => 1.0 / crate::units::VolumeUnit::from_name(unit)?.convert(1e9).0,
        _ => return None,
    };
    Some((number.trim(), per))
}

/// What a cell says as `kind`: none where it says nothing of the kind.
fn cell(m: &Model, kind: ParameterKind, per: Option<f64>, text: &str, decimal: bool) -> Option<Value> {
    let t = text.trim();
    let (t, per) = measured(kind, t).map_or((t, per), |(t, per)| (t, Some(per)));
    let scaled = |per: f64| number(t, decimal).map(|x| json!(settled(x * per)));
    match kind {
        ParameterKind::Text | ParameterKind::Key => Some(json!(t)),
        ParameterKind::Number | ParameterKind::Integer | ParameterKind::Angle => scaled(1.0),
        ParameterKind::Length => match per {
            Some(per) if number(t, decimal).is_some() => scaled(per),
            // Written with its unit, or a number in the project's.
            _ => m.units.parse(t).map(|x| json!(settled(x))),
        },
        ParameterKind::Area => scaled(per.unwrap_or_else(|| 1.0 / m.display.area(m.units, 1e6).0)),
        ParameterKind::Volume => scaled(per.unwrap_or_else(|| 1.0 / m.display.volume(m.units, 1e9).0)),
        ParameterKind::YesNo => match t.to_lowercase().as_str() {
            "yes" | "y" | "true" | "1" | "x" => Some(json!(true)),
            "no" | "n" | "false" | "0" => Some(json!(false)),
            _ => None,
        },
    }
    .filter(|v| kind.holds(v))
}

/// The rows of a text with tabs between its columns, one for each line; none for one that is a remark (`#`).
fn tabbed(text: &str) -> Vec<Vec<String>> {
    let row = |l: &str| if l.starts_with('#') { Vec::new() } else { l.split('\t').take(64).map(|x| x.trim().to_string()).collect() };
    text.trim_start_matches('\u{feff}').lines().take(table::MAX_ROWS).map(row).collect()
}

pub(crate) fn import(s: &mut Session, p: &Value) -> R {
    let c = "key_table_import";
    only(c, p, &["name", "path", "replace", "check"])?;
    let path = string(c, p, "path")?.ok_or_else(|| bad(c, "`path` is required, ending .csv or .xlsx"))?;
    let replace = flag(c, p, "replace")?;
    let name = name_param(c, p, "name")?.unwrap_or_else(|| table::stem(&path));
    let lower = path.to_lowercase();
    let bytes = table::bytes_of(&path).map_err(|e| bad(c, e))?;
    // A list written with semicolons has commas for its decimal points.
    let mut decimal = false;
    let read = if lower.ends_with(".xlsx") {
        crate::xlsx::read(&bytes).map_err(|e| bad(c, format!("{path}: {e}")))?
    } else if lower.ends_with(".csv") {
        let text = table::decode(&bytes);
        let first = text.lines().next().unwrap_or("");
        decimal = first.matches(';').count() > first.matches(',').count();
        table::read_csv(&text)
    } else if lower.ends_with(".txt") || lower.ends_with(".tsv") {
        tabbed(&table::decode(&bytes))
    } else {
        return Err(bad(c, format!("{path}: a path ending .csv, .xlsx, or .txt or .tsv for one with tabs between its columns")));
    };
    if read.iter().all(|r| r.iter().all(|x| x.trim().is_empty())) {
        return Err(bad(c, format!("{path}: it is empty")));
    }
    let check = flag(c, p, "check")?;
    let m = &s.model;
    let mut t = m.key_tables.get(&name).cloned().unwrap_or_default();
    let was = t.clone();
    // The line its rows start at: an office's list of keynotes has no headings over it.
    let notes =
        !lower.ends_with(".xlsx") && !lower.ends_with(".csv") && (name == crate::keynotes::TABLE || crate::keynotes::listed_in(m, &name));
    let bare = if notes { crate::keynotes::unheaded(&t, &read) } else { None };
    let first = if bare.is_some() { 1 } else { 2 };
    let (head, body): (Vec<String>, &[Vec<String>]) = match (bare, read.split_first()) {
        (Some(head), _) => {
            for name in head.iter().skip(1).filter(|n| t.column(n).is_none()).cloned().collect::<Vec<_>>() {
                t.columns.push(Column { name, kind: ParameterKind::Text });
            }
            (head, &read)
        }
        (None, Some((head, body))) => (head.clone(), body),
        (None, None) => return Err(bad(c, format!("{path}: it is empty"))),
    };
    // Each heading after the keys' is a column: one there is, or a new one of the kind its unit or its cells say.
    let mut columns: Vec<(usize, Column, Option<f64>)> = Vec::new();
    let mut added_columns: Vec<String> = t.columns.iter().filter(|x| was.column(&x.name).is_none()).map(|x| x.name.clone()).collect();
    for (i, h) in head.iter().enumerate().skip(1).filter(|(_, h)| !h.trim().is_empty()) {
        let (short, unit) = unit_of(h);
        let known = t.column(h.trim()).or_else(|| t.column(short)).cloned();
        let column = match known {
            Some(x) => x,
            None => {
                let filled: Vec<&str> = body.iter().filter_map(|r| r.get(i)).map(|x| x.trim()).filter(|x| !x.is_empty()).collect();
                let kind = match unit {
                    Some((kind, _)) => kind,
                    None if !filled.is_empty() && filled.iter().all(|x| number(x, decimal).is_some()) => ParameterKind::Number,
                    None => ParameterKind::Text,
                };
                let x = Column { name: if unit.is_some() { short } else { h.trim() }.to_string(), kind };
                t.columns.push(x.clone());
                added_columns.push(x.name.clone());
                x
            }
        };
        if columns.iter().any(|(_, x, _)| x.name == column.name) {
            return Err(bad(c, format!("{path}: two of its columns are `{}`", column.name)));
        }
        let per = unit.filter(|(kind, _)| *kind == column.kind).map(|(_, per)| per);
        columns.push((i, column, per));
    }
    let (mut refused, mut more_refused) = (Vec::new(), 0);
    let mut refuse = |line: usize, why: String| {
        if refused.len() < MAX_REFUSED {
            refused.push(json!({"row": line, "why": why}));
        } else {
            more_refused += 1;
        }
    };
    let mut seen = BTreeSet::new();
    let (mut added, mut changed, mut unchanged) = (0usize, 0usize, 0usize);
    'rows: for (n, r) in body.iter().enumerate() {
        let line = n + first;
        let key = r.first().map(|k| k.trim()).unwrap_or_default();
        if key.is_empty() {
            if r.iter().any(|x| !x.trim().is_empty()) {
                refuse(line, "it has no key".into());
            }
            continue;
        }
        if !seen.insert(key.to_string()) {
            refuse(line, format!("key `{key}` is in the file twice; the first one is taken"));
            continue;
        }
        let mut values = was.rows.get(key).map(|x| x.values.clone()).unwrap_or_default();
        for (i, x, per) in &columns {
            let text = r.get(*i).map(|x| x.trim()).unwrap_or_default();
            if text.is_empty() {
                values.remove(&x.name);
                continue;
            }
            match cell(m, x.kind, *per, text, decimal) {
                Some(v) => {
                    // A number that is the one there, but for its unit's rounding, is that one.
                    let same = match (values.get(&x.name).and_then(Value::as_f64), v.as_f64()) {
                        (Some(a), Some(b)) => (a - b).abs() <= 1e-6 * a.abs().max(1e-3),
                        _ => false,
                    };
                    if !same {
                        values.insert(x.name.clone(), v);
                    }
                }
                None => {
                    refuse(
                        line,
                        format!("`{key}`: `{}` holds {}, not `{}`", x.name, kind_word(x.kind), text.chars().take(80).collect::<String>()),
                    );
                    continue 'rows;
                }
            }
        }
        match was.rows.get(key) {
            None => added += 1,
            Some(x) if x.values == values => unchanged += 1,
            Some(_) => changed += 1,
        }
        if !t.rows.contains_key(key) && t.rows.len() >= MAX_ROWS {
            return Err(bad(c, format!("{path}: a table has up to {MAX_ROWS} rows")));
        }
        match t.rows.get_mut(key) {
            Some(x) => x.values = values,
            None => t.row(key).values = values,
        }
    }
    let mut removed = Vec::new();
    if replace {
        for key in t.rows.keys().filter(|k| !seen.contains(*k)).cloned().collect::<Vec<_>>() {
            let by = pickers(m, &name, &key);
            if !by.is_empty() {
                let n: usize = by.values().sum();
                return Err(bad(
                    c,
                    format!("`{key}` isn't in the file and {n} pick it: give them another key first, or keep it (`replace` false)"),
                ));
            }
            t.rows.remove(&key);
            removed.push(key);
        }
    }
    t.check().map_err(|e| bad(c, format!("{path}: {e}")))?;
    if !check {
        let m = s.model_mut();
        if m.key_tables.insert(name.clone(), t).is_none() {
            crate::keynotes::made(m, &name)?;
        }
    }
    let mut out = json!({"name": name, "added": added, "changed": changed, "unchanged": unchanged, "refused": refused});
    if more_refused > 0 {
        out["more_refused"] = json!(more_refused);
    }
    if !added_columns.is_empty() {
        out["columns_added"] = json!(added_columns);
    }
    if !removed.is_empty() {
        out["removed"] = json!(removed);
    }
    if crate::keynotes::listed_in(&s.model, &name)
        && let Some(why) = crate::keynotes::in_the_way(&s.model)
    {
        out["warning"] = json!(why);
    }
    Ok(out)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The sweep's: a table and a pick from it in its base project, and payloads aimed at them.
    pub(crate) fn sweep_payloads(base: &mut Session) -> Vec<(&'static str, Value)> {
        let table = json!({"name": "Sweep", "columns": [{"name": "Rate", "kind": "number"}, {"name": "Wide", "kind": "length"}],
            "rows": [{"key": "One", "values": {"Rate": 1.5, "Wide": 100}}, {"key": "Two"}]});
        for (c, p) in [
            ("key_table", table),
            ("parameter", json!({"name": "Sweep Pick", "kind": "key", "table": "Sweep", "categories": ["wall", "room"]})),
        ] {
            assert!(base.execute(c, &p).is_ok(), "{c} {p}");
        }
        let wall = base.model.elements.iter().find(|(_, e)| e.category() == "wall").map(|(id, _)| *id);
        let d = std::env::temp_dir().join(format!("bimcraft-key-tables-sweep-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&d);
        let file = |name: &str, bytes: &[u8]| {
            let _ = std::fs::write(d.join(name), bytes);
            d.join(name).to_string_lossy().into_owned()
        };
        let mut out: Vec<(&'static str, Value)> = Vec::new();
        for path in [
            file("junk.csv", b"\xff\xfe\x00\xd8,\x00\n,,,\n"),
            file("wide.csv", format!("Key{}\nOne{}\n", ",A".repeat(300), ",1".repeat(300)).as_bytes()),
            file("huge.csv", b"Key,Rate,Wide (ft),(,)\nOne,1e308,1e308,x,y\nTwo,NaN,inf,,\n=1,-1,-,,\n"),
            file("empty.csv", b""),
            file("junk.xlsx", b"PK\x03\x04 not a workbook"),
        ] {
            out.push(("key_table_import", json!({"name": "Sweep", "path": path})));
            out.push(("key_table_import", json!({"path": path, "replace": true})));
        }
        let long = "x".repeat(100_000);
        for p in [
            json!({"rename": "Sweep Pick"}),
            json!({"rename": long}),
            json!({"rename": "Area"}),
            json!({"rename_rows": {"One": "Two"}}),
            json!({"rename_rows": {"One": "", "Two": "One"}}),
            json!({"rename_columns": {"Rate": "Wide", "Wide": "Rate"}}),
            json!({"rename_columns": {"Rate": long}}),
            json!({"remove_rows": ["One", "One"], "replace": "One"}),
            json!({"remove_rows": ["One", "Two"], "replace": null}),
            json!({"remove_columns": ["Rate", "Nope"]}),
            json!({"columns": [{"name": "Rate", "kind": "key"}]}),
            json!({"columns": [{"name": "Rate", "kind": "length"}, {"name": "Rate"}]}),
            json!({"rows": [{"key": "One", "values": {"Rate": f64::MAX}}]}),
            json!({"rows": [{"key": long}, {"key": "a\nb"}]}),
            json!({"rows": {"One": 1}, "columns": 7}),
            json!({"delete": true}),
        ] {
            let mut p = p;
            p["name"] = json!("Sweep");
            out.push(("key_table", p));
        }
        out.extend([
            ("parameter", json!({"name": "Sweep Pick", "delete": true})),
            ("parameter", json!({"name": "Sweep Pick", "table": "Nope"})),
            ("parameter", json!({"name": "Sweep Pick", "scope": "type"})),
            ("parameter", json!({"name": "Sweep Pick", "categories": ["material", "project", "titleblock"]})),
            ("parameter", json!({"name": "Sweep Pick", "rename": "Sweep"})),
            ("modify", json!({"id": wall, "params": {"Sweep Pick": "One"}})),
            ("modify", json!({"id": wall, "params": {"Sweep Pick": ["One", 1e300]}})),
            ("key_table_export", json!({"name": "Sweep", "path": "/nope/there/x.csv"})),
        ]);
        out
    }

    #[test]
    fn a_number_is_read_as_the_file_writes_its_own() {
        assert_eq!(number("1,234.5", false), Some(1234.5));
        assert_eq!(number("1,5", false), None, "neither a thousand nor a point");
        assert_eq!(number("1,5", true), Some(1.5));
        assert_eq!((number("inf", false), number("", false)), (None, None));
    }

    #[test]
    fn an_area_is_read_with_its_unit() {
        let m = Session::new().model;
        for text in ["60 SF", "60 sq ft", "60 sq. ft.", "60ft²", "60 ft2"] {
            let x = cell(&m, ParameterKind::Area, None, text, false).and_then(|v| v.as_f64());
            assert!(x.is_some_and(|x| (x - 5.574_182_4).abs() < 1e-6), "{text}: {x:?}");
        }
        assert_eq!(cell(&m, ParameterKind::Area, None, "60 people", false), None);
        assert_eq!(cell(&m, ParameterKind::Volume, None, "2 m³", false), Some(json!(2.0)));
    }

    #[test]
    fn a_heading_says_its_unit() {
        assert_eq!(unit_of("Width (ft)"), ("Width", Some((ParameterKind::Length, 304.8))));
        assert_eq!(unit_of("Rate (each)"), ("Rate (each)", None));
        let (name, unit) = unit_of("Least (ft²)");
        assert!(name == "Least" && unit.is_some_and(|(k, per)| k == ParameterKind::Area && (per - 0.092_903_04).abs() < 1e-12));
    }
}
