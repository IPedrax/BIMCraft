//! What a schedule's cells are held to: a value that must be there, that no other has, within a range, one of a list, or for
//! which a formula holds. [`problems`] finds the cells that fail; the window marks them and a sheet may. Each check reads its
//! elements one by one, whatever rows the schedule groups them in, and through the schedule's own fields and formulas.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::reckon::FormulaUnits;
use super::{Calculate, Field, Kind, Op, Sort, Table, TableKey, cell, cells, chosen, holds, key_of, rows};
use crate::commands::{bad, category, only};
use crate::engine::Session;
use crate::model::{Element, Id, MAX_TEXT, Model, Schedule};

type R = Result<Value, String>;

/// The most checks a schedule has, and values one lists.
pub const MAX_CHECKS: usize = 32;
pub const MAX_VALUES: usize = 1000;
/// The most problems a command lists.
pub(super) const MAX_LISTED: usize = 1000;

/// What a check asks of a value.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rule {
    /// There is one.
    #[default]
    Required,
    /// No other element has the same; of a value its type keeps, no other type.
    Unique,
    /// From `min` to `max`.
    Range,
    /// One of `values`.
    OneOf,
    /// `formula` comes to yes.
    Formula,
}

impl Rule {
    pub const ALL: [Rule; 5] = [Rule::Required, Rule::Unique, Rule::Range, Rule::OneOf, Rule::Formula];
}

/// One thing a schedule's values of a field are held to.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Check {
    pub field: String,
    pub rule: Rule,
    /// In mm, m² or m³, whatever the project's units.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub formula: Option<String>,
    /// The units the formula's bare numbers are in, as a calculated field's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub units: Option<FormulaUnits>,
    /// What is said of a cell that fails it; what the rule says without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl Check {
    /// Whether it is of field `name`, or its formula reads it.
    pub(crate) fn reads(&self, name: &str) -> bool {
        self.field == name || self.formula.as_deref().is_some_and(|f| super::formula::reads(f, name))
    }
}

/// A cell that fails a check.
#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    /// Which of the schedule's checks.
    pub check: usize,
    /// Its row in the schedule's table, and its column where the field is shown.
    pub row: usize,
    pub column: Option<usize>,
    /// The elements of the row that fail it, and what the first of them says.
    pub ids: Vec<Id>,
    pub value: Value,
}

/// A parameter of the project renamed: the checks of it, and the formulas that read it, follow.
pub(crate) fn renamed(sc: &mut Schedule, from: &str, to: &str) {
    for c in &mut sc.checks {
        if c.field == from {
            c.field = to.to_string();
        }
        if let Some(text) = &mut c.formula {
            *text = super::formula::renamed(text, from, to);
        }
    }
}

/// A parameter that is the schedule's category's no more: the checks that read it go.
pub(crate) fn forget(sc: &mut Schedule, name: &str) {
    sc.checks.retain(|c| !c.reads(name));
}

/// Gives the formulas of `checks` the units their bare numbers are in, `units`, where they are new or not as in `old`.
fn settle_units(old: &[Check], checks: &mut [Check], units: FormulaUnits) {
    for c in checks.iter_mut().filter(|c| c.formula.is_some() && c.units.is_none()) {
        c.units = match old.iter().find(|o| o.field == c.field && o.formula == c.formula) {
            Some(o) => o.units,
            None => Some(units),
        };
    }
}

/// The field of a schedule that formula check `i` is worked out in.
fn formula_field(i: usize, taken: &dyn Fn(&str) -> bool) -> String {
    let mut name = format!("Check {}", i + 1);
    while taken(&name) {
        name.push('x');
    }
    name
}

/// `sc` as its checks read it: a row for each element, a column for each field checked and each formula check, its own calculated
/// fields and filters as they are, in its own order. And which column each check reads.
fn read_as(m: &Model, sc: &Schedule) -> (Schedule, Vec<usize>) {
    let cat = category(&sc.of);
    let available = super::fields_for(m, &cat, sc);
    let own = chosen(sc, &cat);
    let taken = |n: &str| own.iter().any(|f| f.name == n) || available.iter().any(|(a, _)| a == n);
    let plain = |f: &Field| Field {
        name: f.name.clone(),
        formula: f.formula.clone(),
        kind: f.kind,
        units: f.units,
        format: f.format.clone(),
        of_row: f.of_row,
        ..Field::default()
    };
    // Where it calculates with the numbers it shows, its formulas read its other columns as they are formatted.
    let reads = |f: &&Field| f.formula.is_some() || sc.calculate == Calculate::Shown;
    // A register is columns of its own, which no formula reads.
    let mut read: Vec<Field> = own.iter().filter(|f| !super::register::is(&cat, f)).filter(reads).map(plain).collect();
    let mut at = Vec::new();
    for (i, c) in sc.checks.iter().enumerate() {
        let field = match &c.formula {
            Some(formula) if c.rule == Rule::Formula => {
                let name = formula_field(i, &taken);
                Field { name, formula: Some(formula.clone()), kind: Some(Kind::YesNo), units: c.units, ..Field::default() }
            }
            _ => Field { name: c.field.clone(), ..Field::default() },
        };
        let there = read.iter().position(|f| f.name == field.name).unwrap_or_else(|| {
            read.push(field);
            read.len() - 1
        });
        at.push(there);
    }
    // What a message shows beside a formula check is the value of its field.
    for c in sc.checks.iter().filter(|c| c.rule == Rule::Formula) {
        if !read.iter().any(|f| f.name == c.field) {
            read.push(Field { name: c.field.clone(), ..Field::default() });
        }
    }
    let sort = match own.first() {
        Some(first) if sc.sort.is_empty() && !sc.grouped => vec![Sort { field: first.name.clone(), ..Sort::default() }],
        _ => sc.sort.clone(),
    };
    let of = Schedule {
        name: sc.name.clone(),
        of: sc.of.clone(),
        categories: sc.categories.clone(),
        filters: sc.filters.clone(),
        matching: sc.matching,
        fields: read,
        calculate: sc.calculate,
        sort,
        ..Schedule::default()
    };
    (of, at)
}

/// What is wrong with the checks of schedule `sc`, if anything.
pub(super) fn sound(m: &Model, sc: &Schedule) -> Result<(), String> {
    if sc.checks.is_empty() {
        return Ok(());
    }
    if sc.takeoff.is_some() {
        return Err("a material takeoff has no checks: its rows are worked out, not typed".to_string());
    }
    if sc.checks.len() > MAX_CHECKS {
        return Err(format!("it has {} checks; a schedule has up to {MAX_CHECKS}", sc.checks.len()));
    }
    let cat = category(&sc.of);
    let mut kinds: BTreeMap<String, Kind> = super::fields_for(m, &cat, sc).into_iter().collect();
    kinds.extend(chosen(sc, &cat).into_iter().filter(|f| f.formula.is_some()).map(|f| (f.name, f.kind.unwrap_or_default())));
    for (i, c) in sc.checks.iter().enumerate() {
        let who = format!("check {} (`{}`)", i + 1, c.field);
        let Some(kind) = kinds.get(&c.field).copied() else {
            return Err(format!("{who}: {cat}s have no such field"));
        };
        if cat == "sheet" && c.field == super::register::FIELD {
            return Err(format!("{who}: it is a column for each revision, which no check reads"));
        }
        let has = [
            ("min", c.min.is_some(), c.rule == Rule::Range),
            ("max", c.max.is_some(), c.rule == Rule::Range),
            ("values", !c.values.is_empty(), c.rule == Rule::OneOf),
            ("formula", c.formula.is_some(), c.rule == Rule::Formula),
        ];
        if let Some((what, ..)) = has.iter().find(|(_, there, wanted)| *there && !*wanted) {
            return Err(format!("{who}: `{what}` isn't for the rule {}", json!(c.rule)));
        }
        match c.rule {
            Rule::Range => {
                if kind.worded() || kind == Kind::YesNo {
                    return Err(format!("{who}: it holds {}, and only numbers have a range", super::holding(kind)));
                }
                if c.min.is_none() && c.max.is_none() {
                    return Err(format!("{who}: a range needs a `min`, a `max` or both"));
                }
                if [c.min, c.max].into_iter().flatten().any(|x| !x.is_finite()) || c.min.zip(c.max).is_some_and(|(a, b)| a > b) {
                    return Err(format!("{who}: a range is from a `min` to a `max` no smaller"));
                }
            }
            Rule::OneOf => {
                if c.values.is_empty() || c.values.len() > MAX_VALUES {
                    return Err(format!("{who}: `values` lists 1 to {MAX_VALUES} values"));
                }
                if c.values
                    .iter()
                    .any(|v| !matches!(v, Value::String(t) if t.chars().count() <= MAX_TEXT) && !v.is_number() && !v.is_boolean())
                {
                    return Err(format!("{who}: a value is a text of up to {MAX_TEXT} characters, a number, or true or false"));
                }
            }
            Rule::Formula if c.formula.as_deref().is_none_or(|f| f.trim().is_empty()) => {
                return Err(format!("{who}: it needs a `formula`"));
            }
            _ => {}
        }
        if c.message.as_ref().is_some_and(|t| t.chars().count() > MAX_TEXT || t.contains(['\n', '\r'])) {
            return Err(format!("{who}: `message` is one line of up to {MAX_TEXT} characters"));
        }
    }
    // Its formulas are held to what a calculated field's are.
    if sc.checks.iter().any(|c| c.rule == Rule::Formula) {
        super::check(m, &read_as(m, sc).0).map_err(|e| format!("a check's formula: {e}"))?;
    }
    Ok(())
}

/// The cells of `table`, that of schedule `sc` ([`super::table_kept`], or with its hidden columns), that fail its checks: by
/// row, then by check. `view` names the schedule, as there.
pub fn problems(m: &Model, view: Option<Id>, sc: &Schedule, table: &Table) -> Result<Vec<Problem>, String> {
    if sc.checks.is_empty() || sc.takeoff.is_some() {
        return Ok(Vec::new());
    }
    let (of, at) = read_as(m, sc);
    let key = TableKey::Checked(Box::new(key_of(m, view, sc)));
    let read: Arc<Table> = if super::reads_types(sc) {
        rows::settled(m, &key, &of, None)?
    } else {
        m.derived.kept_table(&m.elements, key.clone(), || rows::table(m, &key, &of, None))?
    };
    let row_of = places(table, &read);
    let mut found: BTreeMap<(usize, usize), Problem> = BTreeMap::new();
    for (i, c) in sc.checks.iter().enumerate() {
        let Some(&column) = at.get(i) else { continue };
        let kind = read.columns.get(column).map(|x| x.kind);
        let value = |r: usize| read.rows.get(r).and_then(|row| row.get(column)).unwrap_or(&Value::Null);
        // A word where a number goes (an area that isn't enclosed) says there is none.
        let empty = |v: &Value| v.is_null() || v.as_str().is_some_and(|t| t.trim().is_empty() || kind.is_some_and(|k| !k.worded()));
        let fails: Vec<usize> = if c.rule == Rule::Unique {
            twice(m, &c.field, &read, &value)
        } else {
            let wrong = |v: &Value| match c.rule {
                Rule::Required => empty(v),
                _ if empty(v) => false,
                Rule::Range => {
                    c.min.is_some_and(|x| holds(Op::Less, &json!(x), v, kind, m.units))
                        || c.max.is_some_and(|x| holds(Op::Greater, &json!(x), v, kind, m.units))
                }
                Rule::OneOf => !c.values.iter().any(|x| holds(Op::Equals, x, v, kind, m.units)),
                Rule::Formula => v.as_bool() == Some(false),
                Rule::Unique => false,
            };
            (0..read.rows.len()).filter(|r| wrong(value(*r))).collect()
        };
        let shown = table.columns.iter().position(|x| x.field == c.field);
        let said = read.columns.iter().position(|x| x.field == c.field);
        for r in fails {
            let (Some(Some(row)), Some(id)) = (row_of.get(r).copied(), read.ids.get(r).and_then(|x| x.first())) else { continue };
            let value = || said.and_then(|s| read.rows.get(r)?.get(s)).cloned().unwrap_or(Value::Null);
            let p = found.entry((row, i)).or_insert_with(|| Problem { check: i, row, column: shown, ids: Vec::new(), value: value() });
            if p.ids.last() != Some(id) {
                p.ids.push(*id);
            }
        }
    }
    Ok(found.into_values().collect())
}

/// The row of `table` each row of `read`, one for each element, is in. The two list the same elements in one order, the first
/// maybe grouped; where they don't (a cut list), a row is its element's first.
fn places(table: &Table, read: &Table) -> Vec<Option<usize>> {
    let listed: Vec<(usize, Id)> = table.ids.iter().enumerate().flat_map(|(r, ids)| ids.iter().map(move |id| (r, *id))).collect();
    let alike = listed.len() == read.ids.len() && listed.iter().zip(&read.ids).all(|((_, id), ids)| ids.first() == Some(id));
    if alike {
        return listed.into_iter().map(|(r, _)| Some(r)).collect();
    }
    let mut first: HashMap<Id, usize> = HashMap::new();
    for (r, id) in listed {
        first.entry(id).or_insert(r);
    }
    read.ids.iter().map(|ids| ids.first().and_then(|id| first.get(id)).copied()).collect()
}

/// The rows of `read` whose value of `field` another element has too, or, of a value the type keeps, another type.
fn twice<'a>(m: &Model, field: &str, read: &Table, value: &dyn Fn(usize) -> &'a Value) -> Vec<usize> {
    #[derive(PartialEq, Eq)]
    enum Owner {
        Element(Id),
        Type(String),
    }
    let mut of: HashMap<String, (Owner, bool, Vec<usize>)> = HashMap::new();
    for (r, ids) in read.ids.iter().enumerate() {
        let text = cell(value(r)).trim().to_lowercase();
        let Some(id) = ids.first().filter(|_| !text.is_empty()) else { continue };
        let owner = cells::type_of(m, *id, field).map_or(Owner::Element(*id), Owner::Type);
        match of.get_mut(&text) {
            Some((first, more, rows)) => {
                *more |= *first != owner;
                rows.push(r);
            }
            None => {
                of.insert(text, (owner, false, vec![r]));
            }
        }
    }
    let mut out: Vec<usize> = of.into_values().filter(|(_, more, _)| *more).flat_map(|(_, _, rows)| rows).collect();
    out.sort_unstable();
    out
}

/// What is said of a cell that fails `c`, in English: its own message, or its rule's.
pub fn said(c: &Check) -> String {
    if let Some(text) = c.message.as_ref().filter(|t| !t.trim().is_empty()) {
        return text.clone();
    }
    match c.rule {
        Rule::Required => "it has no value".into(),
        Rule::Unique => "another has the same value".into(),
        Rule::Range => match (c.min, c.max) {
            (Some(a), Some(b)) => format!("it is outside {a} to {b}"),
            (Some(a), None) => format!("it is less than {a}"),
            (_, b) => format!("it is more than {}", b.unwrap_or_default()),
        },
        Rule::OneOf => "it isn't one of the values allowed".into(),
        Rule::Formula => format!("`{}` doesn't hold", c.formula.as_deref().unwrap_or_default()),
    }
}

/// What a row is called: the first thing it says.
pub(super) fn row_name(row: &[Value]) -> String {
    row.iter().map(cell).find(|t| !t.trim().is_empty()).unwrap_or_default()
}

pub(crate) fn schedule_check(s: &mut Session, p: &Value) -> R {
    let c = "schedule_check";
    only(c, p, &["schedule", "checks", "on_sheet"])?;
    let (mut view, mut sc) = cells::named_in(c, &s.model, p)?;
    let mut changed = false;
    match p.get("checks") {
        None => {}
        Some(Value::Null) => (sc.checks, changed) = (Vec::new(), true),
        Some(v) => {
            let mut checks: Vec<Check> = serde_json::from_value(v.clone()).map_err(|e| bad(c, format!("`checks`: {e}")))?;
            settle_units(&sc.checks, &mut checks, FormulaUnits::of(&s.model));
            (sc.checks, changed) = (checks, true);
        }
    }
    match p.get("on_sheet") {
        None | Some(Value::Null) => {}
        Some(v) => (sc.checks_on_sheet, changed) = (v.as_bool().ok_or_else(|| bad(c, "`on_sheet` is true or false"))?, true),
    }
    if changed {
        view = Some(kept_as(c, s, view, &sc)?);
    }
    let m = &*s.model;
    super::check(m, &sc).map_err(|e| bad(c, e))?;
    let table = super::table_kept(m, view, &sc).map_err(|e| bad(c, e))?;
    let found = problems(m, view, &sc, &table).map_err(|e| bad(c, e))?;
    let list: Vec<Value> = found
        .iter()
        .take(MAX_LISTED)
        .filter_map(|x| {
            let check = sc.checks.get(x.check)?;
            let row = table.rows.get(x.row).map(|r| row_name(r)).unwrap_or_default();
            Some(json!({"check": x.check, "rule": check.rule, "field": check.field, "row": row, "elements": x.ids, "value": x.value,
                        "message": said(check)}))
        })
        .collect();
    Ok(json!({"schedule": sc.name, "checks": sc.checks, "count": found.len(), "problems": list}))
}

/// Schedule `sc` put in the project in place of element `view`; one every project has becomes the project's own by it.
pub(super) fn kept_as(c: &str, s: &mut Session, view: Option<Id>, sc: &Schedule) -> Result<Id, String> {
    let mut sc = sc.clone();
    match view {
        Some(id) => {
            s.model_mut().elements.insert(id, Element::Schedule(sc));
            Ok(id)
        }
        None if sc.name.is_empty() => Err(bad(c, format!("the project has no schedule of {}s of its own: make one first", sc.of))),
        None => {
            sc.standard = true;
            Ok(s.model_mut().insert(Element::Schedule(sc)))
        }
    }
}
