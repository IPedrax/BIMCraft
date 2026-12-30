//! The Revision Register: a field of a sheet list which stands for a column for each revision of the project's current revision
//! system, in the list's order, headed by the revision's description or its date ([`Register`]). A sheet's cell is the number that
//! revision has there, and empty where the sheet hasn't it. The columns are made as the table is, so they follow the list; the
//! schedule keeps the one field, whose width, headings and looks are all of theirs.
//!
//! As one value ([`FIELD`] itself, which filters and sorting read) it is the sheet's numbers, `1, 3`.

use bimcraft_i18n::msg;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::Field;
use crate::commands::category;
use crate::ids::Guid;
use crate::model::{Model, Schedule};

/// The field's name.
pub const FIELD: &str = msg!("Revision Register");

/// What heads each column.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Register {
    #[default]
    Description,
    Date,
}

impl Register {
    pub const ALL: [Register; 2] = [Register::Description, Register::Date];
}

/// Whether field `f` of a schedule of `cat` is a register.
pub fn is(cat: &str, f: &Field) -> bool {
    cat == "sheet" && f.formula.is_none() && f.name == FIELD
}

/// The revision a column's field `name` is of, where it is a register's.
pub fn revision_of(name: &str) -> Option<Guid> {
    Guid::parse(name.strip_prefix(FIELD)?.strip_prefix(' ')?)
}

/// The field of the schedule a column's `name` is of: a register's column is its register's, any other's its own.
pub fn field_of(name: &str) -> &str {
    if revision_of(name).is_some() { FIELD } else { name }
}

/// What revision `i` of the list is headed by: what `by` says, else whatever else says which one it is.
fn heading(m: &Model, i: usize, numbers: &[String], by: Register) -> String {
    let Some(r) = m.revisions.get(i) else { return String::new() };
    let number = numbers.get(i).map_or("", String::as_str);
    let said = match by {
        Register::Description => [r.description.as_str(), r.date.as_str(), number],
        Register::Date => [r.date.as_str(), r.description.as_str(), number],
    };
    let of = |s: &&&str| !s.trim().is_empty();
    said.iter().find(of).map_or_else(|| format!("{} {}", m.language.word("Revision"), m.revision_sequence(i)), |s| s.to_string())
}

/// The fields of a table of `cat`, from the schedule's `fields`: each register's in its place, one for each revision. With no
/// revisions it stays as it is, one empty column. Each comes with the place of the field it is of.
pub(super) fn columns(m: &Model, cat: &str, fields: Vec<Field>) -> Vec<(usize, Field)> {
    let mut out = Vec::with_capacity(fields.len());
    for (at, f) in fields.into_iter().enumerate() {
        if !is(cat, &f) || m.current_revisions().next().is_none() {
            out.push((at, f));
            continue;
        }
        let (numbers, by) = (m.revision_numbers(), f.register.unwrap_or_default());
        out.extend(m.current_revisions().map(|(i, r)| {
            let over = f.over.clone().or_else(|| f.heading.as_ref().map(|h| h.replace(['\n', '\r'], " ")).filter(|h| !h.trim().is_empty()));
            (at, Field { name: format!("{FIELD} {}", r.guid), heading: Some(heading(m, i, &numbers, by)), over, ..f.clone() })
        }));
    }
    out
}

/// What `sheet`, a sheet's JSON, holds of field `name`: of a register's column its revision's number there, of the register the
/// sheet's numbers; none for any other field.
pub(super) fn value(sheet: &Value, name: &str) -> Option<Value> {
    let of = revision_of(name);
    if of.is_none() && name != FIELD {
        return None;
    }
    let on = sheet.get("revision_register").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    let number = |r: &Value| r.get("number").and_then(Value::as_str).filter(|n| !n.is_empty()).map(String::from);
    let said = match of.map(|g| g.to_string()) {
        Some(g) => on.iter().find(|r| r.get("revision").and_then(Value::as_str) == Some(&g)).and_then(number),
        None => Some(on.iter().filter_map(number).collect::<Vec<_>>().join(", ")).filter(|t| !t.is_empty()),
    };
    Some(said.map_or(Value::Null, Value::String))
}

/// Which of `sc`'s fields ([`super::fields_of`]) each column of its table is, `hidden` ones among them
/// ([`super::table_with_hidden`]).
pub fn columns_of(m: &Model, sc: &Schedule, hidden: bool) -> Vec<usize> {
    let shown = |(at, f): (usize, Field)| (hidden || !f.hidden).then_some(at);
    columns(m, &category(&sc.of), super::fields_of(sc)).into_iter().filter_map(shown).collect()
}
