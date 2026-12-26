//! Keynotes: a table of the user's own of keys and their texts, kept with the project as a classification table is, its
//! keys on the types of what is built, shown by tags, and listed with their texts by a **keynote legend**, a schedule of
//! the category `keynote`.
//!
//! BIMCraft ships no keynote table. A file is what offices keep: a line for each keynote, its key, its text and the key
//! above it parted by tabs, with no headings and `#` before a remark; or a `.csv` or `.xlsx`, with or without headings.

pub mod tags;

use std::collections::{BTreeMap, BTreeSet, HashMap};

use bimcraft_i18n::msg;
use serde_json::{Value, json};

use super::{Binding, CODE_HEADINGS, Form, Item, ReadTable, TITLE_HEADINGS, Table, heading, leave_out, table_from_rows};
use crate::ids::{Guid, Id};
use crate::model::{Element, MAX_TEXT, Model, Schedule, Scope};
use crate::parameters;
use crate::schedule::{Field, Sort};

/// The system keynotes are, among [`super::SYSTEMS`], and the category a legend is a schedule of.
pub const KEYNOTE: &str = "keynote";

/// A keynote file's rows.
pub fn read_file(path: &str) -> Result<ReadTable, String> {
    let bytes = parameters::table::bytes_of(path)?;
    let rows = if path.to_lowercase().ends_with(".xlsx") || bytes.starts_with(b"PK") {
        crate::xlsx::read(&bytes)?
    } else {
        rows_of(&parameters::table::decode(&bytes))
    };
    let read = read_rows(rows);
    if read.items.is_empty() {
        return Err(format!("{path} holds no keynotes: a line for each, its key, its text and the key above it, parted by tabs"));
    }
    Ok(read)
}

/// A text's rows: by tabs where a line that isn't a remark has one, as a keynote's text may hold any comma, else as a `.csv`.
fn rows_of(text: &str) -> Vec<Vec<String>> {
    if text.lines().any(|l| !l.trim_start().starts_with('#') && l.contains('\t')) {
        return text.lines().map(|l| l.split('\t').map(|c| c.trim().to_string()).collect()).collect();
    }
    parameters::table::read_csv(text)
}

/// Keynotes from a file's rows: under its headings where it has them, else the key, the text and the key above it.
fn read_rows(mut rows: Vec<Vec<String>>) -> ReadTable {
    // A remark leaves an empty row, so that what is said of a row still counts them as the file does.
    rows.iter_mut().filter(|r| r.first().is_some_and(|c| c.trim_start().starts_with('#'))).for_each(Vec::clear);
    let headed = rows.iter().find(|r| r.iter().any(|c| !c.trim().is_empty())).is_some_and(|r| {
        let has = |names: &[&str]| r.iter().any(|c| names.contains(&heading(c).as_str()));
        has(CODE_HEADINGS) && has(TITLE_HEADINGS)
    });
    let mut read = table_from_rows(&rows, None);
    if !headed {
        let mut above: HashMap<&str, &str> = HashMap::new();
        for r in &rows {
            if let Some(key) = r.first().map(|c| c.trim()).filter(|k| !k.is_empty()) {
                above.entry(key).or_insert_with(|| r.get(2).map_or("", |p| p.trim()));
            }
        }
        for i in &mut read.items {
            i.parent = above.get(i.code.as_str()).filter(|p| **p != i.code && above.contains_key(*p)).map(|p| p.to_string());
        }
    }
    for (n, r) in rows.iter().enumerate() {
        if r.iter().any(|c| c.trim().chars().count() > MAX_TEXT) {
            leave_out(&mut read, format!("row {}: its text past {MAX_TEXT} characters", n + 1));
        }
    }
    read
}

/// The parameters that hold keys, each with the keynote table it takes them from.
fn bound(m: &Model) -> impl Iterator<Item = (&Binding, &Table)> {
    m.classification
        .bindings
        .iter()
        .filter(|b| b.form == Form::Code)
        .filter_map(|b| Some((b, m.classification.tables.get(&b.table).filter(|t| t.system == KEYNOTE)?)))
}

/// The texts beside the keys held put as table `name` now words them, after it is loaded again. A key it no longer has keeps
/// its text, and `classification_check` names it.
pub(super) fn reword(m: &mut Model, name: &str) {
    let texts: BTreeMap<String, String> = match m.classification.tables.get(name).filter(|t| t.system == KEYNOTE) {
        Some(t) => t.items.iter().map(|i| (i.code.clone(), i.title.clone())).collect(),
        None => return,
    };
    let pairs: Vec<(String, String)> = m
        .classification
        .bindings
        .iter()
        .filter(|b| b.table == name && b.form == Form::Code)
        .filter_map(|b| Some((b.parameter.clone(), b.title.clone()?)))
        .collect();
    for (key, title) in pairs {
        let of_types: Vec<(Guid, Value)> = m
            .parameters
            .get(&key)
            .map_or_else(Vec::new, |p| p.type_values.iter().filter_map(|(g, v)| Some((*g, json!(texts.get(v.as_str()?)?)))).collect());
        if let Some(p) = m.parameters.get_mut(&title).filter(|_| !of_types.is_empty()) {
            p.type_values.extend(of_types);
        }
        let own: Vec<(Id, Value)> = m
            .elements
            .iter()
            .filter_map(|(id, e)| Some((*id, json!(texts.get(e.params()?.get(&key)?.as_str()?)?))))
            .filter(|(id, v)| m.elements.get(*id).and_then(Element::params).and_then(|p| p.get(&title)) != Some(v))
            .collect();
        for (id, v) in own {
            if let Some(p) = m.elements.get_mut(id).and_then(Element::params_mut) {
                p.insert(title.clone(), v);
            }
        }
    }
}

/// A new keynote legend: a row for each keynote in use, by its key.
pub fn legend(name: String) -> Schedule {
    let field = |name: &str| Field { name: name.into(), ..Field::default() };
    Schedule {
        name,
        of: KEYNOTE.into(),
        fields: vec![field(KEY), field(TEXT)],
        sort: vec![Sort { field: KEY.into(), descending: false, footer: false }],
        grouped: true,
        ..Schedule::default()
    }
}

/// A legend's columns.
pub(crate) const KEY: &str = msg!("Key Value");
pub(crate) const TEXT: &str = msg!("Keynote Text");
pub(crate) const GROUP: &str = msg!("Keynote Group");
pub(crate) const TAGGED: &str = msg!("Tagged");

/// The keynotes in use: a legend's rows before its filters, and the tags that say them, each with the element whose row it says:
/// its host's, or, of a layer or of a place, its own.
#[derive(Debug, Default)]
pub(crate) struct Notes {
    rows: Vec<(Id, Value)>,
    tags: BTreeMap<Id, Id>,
}

impl Notes {
    /// The elements whose rows a tag that `views` letter says, each a view and whether it is its ceiling plan.
    pub(crate) fn lettered_in(&self, m: &Model, views: impl IntoIterator<Item = (Guid, bool)>) -> BTreeSet<Id> {
        let lettered = |(view, up)| crate::render::tags_lettered(m, view, up, self.tags.keys().copied());
        views.into_iter().flat_map(lettered).filter_map(|tag| self.tags.get(&tag).copied()).collect()
    }
}

#[cfg(test)]
thread_local! {
    /// How many times this thread found the keynotes in use.
    pub(crate) static FOUND: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The keynotes in use, found once for the state of the elements: every sheet a legend stands on asks them.
pub(crate) fn notes(m: &Model) -> std::sync::Arc<Notes> {
    m.derived.notes(&m.elements, || find(m))
}

/// A legend's rows: one for each element with a keynote, so that they count and pick what has it, with the keynote's text as
/// its table has it, the text of the key above, and whether a tag of the element shows it.
pub(crate) fn rows(m: &Model) -> Vec<(Id, &Element, Value)> {
    notes(m).rows.iter().filter_map(|(id, v)| Some((*id, m.elements.get(*id)?, v.clone()))).collect()
}

fn find(m: &Model) -> Notes {
    #[cfg(test)]
    FOUND.set(FOUND.get() + 1);
    // A tag of a layer or of a place is a row of its own.
    let said = tags::says(m, &bound(m).flat_map(|(b, _)| std::iter::once(&b.parameter).chain(&b.title)).map(String::as_str).collect());
    let shown: BTreeSet<Id> = said.values().copied().collect();
    let mut out = Vec::new();
    for (b, table) in bound(m) {
        let Some(p) = m.parameters.get(&b.parameter) else { continue };
        let by_key: HashMap<&str, usize> = table.items.iter().enumerate().map(|(n, i)| (i.code.as_str(), n)).collect();
        let parents = table.parents();
        for (&id, e) in &m.elements {
            if (p.scope == Scope::Type && p.type_values.is_empty()) || !p.categories.iter().any(|c| c == e.category()) {
                continue;
            }
            let Some(key) = parameters::value_of(m, e, &b.parameter, p).and_then(Value::as_str) else { continue };
            let n = by_key.get(key).copied();
            let item: Option<&Item> = n.and_then(|n| table.items.get(n));
            let group = n.and_then(|n| parents.get(n).copied().flatten()).and_then(|n| table.items.get(n));
            let told = json!({
                "id": id, "key": key, "text": item.map(|i| &i.title), "group": group.map(|i| &i.title), "tagged": shown.contains(&id),
                "category": e.category(), "type": parameters::type_entry(e).map(|(_, t)| t), "level": m.level_of(e).map(|l| m.guid(l)),
            });
            out.push((id, told));
        }
    }
    out.extend(tags::rows(m));
    Notes { rows: out, tags: said }
}
