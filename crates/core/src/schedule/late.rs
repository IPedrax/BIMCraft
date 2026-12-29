//! Fields worked out from the row as it stands (`Field::of_row`): once a schedule's rows are made and grouped, each reads the
//! other columns of its row, a group's sums and counts among them, and what a column adds up to over the schedule and over the
//! row's group by the first sort field (`total(Area)`, `subtotal(Area)`).

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use serde_json::Value;

use super::groups::Band;
use super::rows::Made;
use super::{Field, Formula, Kind, ROW_NUMBER, Reckoning, Schedule, Show, average, formula, shown_formatted, sum};
use crate::model::Model;

/// The least, the greatest or both of `values` of a column of `kind`, as `f` asks: both, a range as the column shows them.
pub(super) fn extremes(m: &Model, kind: Kind, f: &Field, values: impl Iterator<Item = Value>) -> Value {
    let numbers: Vec<f64> = values.filter_map(|v| v.as_f64()).collect();
    let Some(lo) = numbers.iter().copied().reduce(f64::min) else { return Value::Null };
    let hi = numbers.iter().copied().fold(lo, f64::max);
    if lo == hi || !f.greatest {
        return serde_json::json!(lo);
    }
    if !f.least {
        return serde_json::json!(hi);
    }
    let show =
        Show { units: m.units, display: &m.display, decimals: m.decimals, show_units: false, signs: m.signs.clone(), rounding: m.rounding };
    let said = |x: f64| shown_formatted(show.clone(), kind, f.format.as_ref(), &serde_json::json!(x));
    let (lo, hi) = (said(lo), said(hi));
    Value::String(if lo == hi { lo } else { format!("{lo} – {hi}") })
}

/// Whether the fields worked out from the row as shown read only columns there are, none such itself; and nothing worked out
/// before the rows stand, a filter, a sort or another formula, reads one.
pub(super) fn sound(m: &Model, sc: &Schedule, cat: &str, fields: &[Field]) -> Result<(), String> {
    let numbered = |f: &Field| super::numbers_rows(m, cat, f);
    let late = |n: &str| fields.iter().any(|f| f.of_row && f.name == n);
    if let Some(f) = fields.iter().find(|f| numbered(f) && f.reckons()) {
        return Err(format!("field `{}` numbers the rows; it has no total", f.name));
    }
    let numbers = fields.iter().any(numbered) || !super::fields(m, cat).iter().any(|(n, _)| n == ROW_NUMBER);
    let late = |n: &str| late(n) || numbers && n == ROW_NUMBER;
    for f in fields {
        let Some(text) = f.formula.as_deref() else {
            if f.of_row {
                return Err(format!("field `{}`: only a calculated field is worked out from the row; give it a formula", f.name));
            }
            continue;
        };
        let read = formula::names(text)?;
        if let Some(n) = read.iter().find(|n| late(n) && !(f.of_row && *n == ROW_NUMBER)) {
            return Err(format!("calculated field `{}` reads `{n}`, which is worked out once the rows stand", f.name));
        }
        if f.of_row
            && let Some(n) = read.iter().find(|n| !fields.iter().any(|x| x.name == **n))
        {
            return Err(format!(
                "calculated field `{}` is worked out from the row: add `{n}` to the schedule's fields (it may be hidden)",
                f.name
            ));
        }
        if !f.of_row && formula::totals(text) {
            return Err(format!("calculated field `{}`: `total` and `subtotal` need `of_row`, worked out from the row as shown", f.name));
        }
    }
    let mut read = sc.sort.iter().map(|s| &s.field).chain(sc.filters.iter().flat_map(|f| std::iter::once(&f.field).chain(&f.to)));
    match read.find(|n| late(n)) {
        Some(n) => Err(format!("`{n}` is worked out once the rows stand: nothing sorts or filters by it")),
        None => Ok(()),
    }
}

/// The rows of a schedule that has such fields, and what each is of.
pub(super) struct Late<'a> {
    pub(super) m: &'a Model,
    pub(super) fields: &'a [Field],
    pub(super) by: &'a Reckoning<'a>,
    /// Its elements' rows, sorted, and which of them each row of the table is of.
    pub(super) made: &'a [Arc<Made>],
    pub(super) spans: &'a [Range<usize>],
    /// The columns of areas, whose numbers count as they are rounded.
    pub(super) areas: &'a [usize],
}

impl Late<'_> {
    fn at(&self, name: &str) -> Option<(usize, &Field)> {
        self.fields.iter().enumerate().find(|(_, f)| f.name == name)
    }

    /// What field `name` adds up to over the elements' rows `over`.
    fn sum(&self, name: &str, over: Range<usize>) -> Value {
        let Some((i, _)) = self.at(name) else { return Value::Null };
        let area = self.areas.contains(&i);
        let one = |v: &Value| match v.as_f64().filter(|_| area) {
            Some(m2) => super::rounded_area(self.m, m2),
            None => v.clone(),
        };
        let rows = self.made.get(over).unwrap_or_default();
        sum(rows.iter().filter_map(|r| r.cells.get(i)).map(|v| self.by.counted(self.m, name, one(v))))
    }

    /// The elements' rows of each row's group by the first sort field.
    fn groups(&self) -> Vec<Range<usize>> {
        let same = |a: usize, b: usize| match (self.made.get(a), self.made.get(b)) {
            (Some(a), Some(b)) => a.keys.first().zip(b.keys.first()).is_none_or(|(a, b)| a.order(b) == Ordering::Equal),
            _ => false,
        };
        let mut out: Vec<Range<usize>> = Vec::new();
        for i in 0..self.made.len() {
            match out.last_mut() {
                Some(g) if same(g.start, i) => g.end = i + 1,
                _ => out.push(i..i + 1),
            }
        }
        out
    }

    /// Each such field of each row, worked out.
    pub(super) fn work(&self, rows: &mut [Vec<Value>]) {
        let groups = self.groups();
        let mut sums: BTreeMap<(String, usize), Value> = BTreeMap::new();
        let late: Vec<(usize, Formula)> = self
            .fields
            .iter()
            .enumerate()
            .filter(|(_, f)| f.of_row)
            .filter_map(|(i, f)| Some((i, Formula { text: f.formula.as_deref()?, units: f.units, kind: f.kind.unwrap_or_default() })))
            .collect();
        for (row, span) in rows.iter_mut().zip(self.spans) {
            let group = groups.partition_point(|g| g.end <= span.start);
            for (i, formula) in &late {
                let v = self.by.worked(self.m, formula, &mut |n: &str| match formula::of_column(n) {
                    Some((f, name)) => {
                        let (at, over) = match groups.get(group).filter(|_| f == "subtotal") {
                            Some(g) => (group, g.clone()),
                            None => (usize::MAX, 0..self.made.len()),
                        };
                        sums.entry((name.to_string(), at)).or_insert_with(|| self.sum(name, over)).clone()
                    }
                    None => {
                        let v = self.at(n).and_then(|(i, _)| row.get(i)).cloned().unwrap_or(Value::Null);
                        self.by.counted(self.m, n, v)
                    }
                });
                if let Some(cell) = row.get_mut(*i) {
                    *cell = v;
                }
            }
        }
    }

    /// What such a field comes to over `rows`, as its column asks.
    fn over(&self, i: usize, f: &Field, rows: &[Vec<Value>]) -> Value {
        let column = rows.iter().filter_map(|r| r.get(i)).map(|v| self.by.counted(self.m, &f.name, v.clone()));
        if f.total {
            sum(column)
        } else if f.middle {
            average(column)
        } else if f.least || f.greatest {
            extremes(self.m, self.by.kind(&f.name), f, column)
        } else {
            Value::Null
        }
    }

    /// The totals of such fields under the rows, and in the groups' footers, whose cells are the columns shown.
    pub(super) fn close(&self, rows: &[Vec<Value>], totals: &mut Option<Vec<Value>>, bands: &mut [Band]) {
        let late = || self.fields.iter().enumerate().filter(|(_, f)| f.of_row);
        if let Some(totals) = totals {
            for (i, f) in late() {
                if let Some(v) = totals.get_mut(i) {
                    *v = self.over(i, f, rows);
                }
            }
        }
        for b in bands.iter_mut().filter(|b| b.footer) {
            let of = rows.get(b.from..b.before).unwrap_or_default();
            for (i, f) in late().filter(|(_, f)| !f.hidden) {
                let shown = self.fields.iter().take(i).filter(|f| !f.hidden).count();
                if let Some(v) = b.cells.get_mut(shown) {
                    *v = self.over(i, f, of);
                }
            }
        }
    }
}
