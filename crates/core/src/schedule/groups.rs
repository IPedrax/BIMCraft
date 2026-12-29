//! A schedule's groups on paper: a heading over the rows that share a sort field's value, and a footer under them with their
//! totals. They stand between a table's rows, never among them: a row stays its elements', so typing, checks, snapshots and
//! Excel read the same rows with groups or without.

use serde_json::Value;

use super::rows::Made;
use super::{Column, FieldFormat, Kind, Schedule, Show, Sort, Table};
use crate::ids::Id;
use crate::model::Model;

/// The most sort fields that have a heading or a footer.
pub const MAX_LEVELS: usize = 4;

/// What a line of the schedule within one is ([`super::embed`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Within {
    /// Whether it is that schedule's headings.
    pub heading: bool,
    /// The elements it is of.
    pub of: Vec<Id>,
}

/// A heading or a footer of a group of rows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Band {
    /// The row it stands over; as many as there are rows, under the last.
    pub before: usize,
    /// The first row of its group.
    pub from: usize,
    /// Whether it closes its group with its totals; else it opens it.
    pub footer: bool,
    /// Which of the sort fields groups it, the outermost 0.
    pub level: usize,
    /// The sort field, as its column is headed, and what its group shares.
    pub field: String,
    pub kind: Kind,
    pub format: Option<FieldFormat>,
    pub value: Value,
    /// Whether it is an empty line, which says nothing and has no totals.
    pub blank: bool,
    /// Whether it leaves out what it is of.
    pub untitled: bool,
    /// How many elements it is of, and whether it says so.
    pub count: usize,
    pub counted: bool,
    /// A line of the schedule within it, its texts in `cells`: no group's heading or footer.
    pub within: Option<Within>,
    /// A footer's totals, each under its column, `null` under the rest.
    pub cells: Vec<Value>,
}

/// A line of a table as it is read down: one of its rows, or one of its bands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    Row(usize),
    Band(usize),
}

impl Table {
    /// Its rows and the bands between them, down the page; its totals are no line of these.
    pub fn lines(&self) -> Vec<Line> {
        let mut out = Vec::with_capacity(self.rows.len() + self.bands.len());
        let mut bands = self.bands.iter().enumerate().peekable();
        for r in 0..=self.rows.len() {
            while let Some((i, _)) = bands.next_if(|(_, b)| b.before <= r) {
                out.push(Line::Band(i));
            }
            if r < self.rows.len() {
                out.push(Line::Row(r));
            }
        }
        out
    }
}

/// Whether any of `sort` groups its rows under a heading or over a footer.
pub(super) fn any(sort: &[Sort]) -> bool {
    sort.iter().any(|s| s.header || s.footer)
}

/// Whether the groups of `sort` are sound.
pub(super) fn sound(sort: &[Sort]) -> Result<(), String> {
    if sort.iter().filter(|s| s.header || s.footer).count() > MAX_LEVELS {
        return Err(format!("sorting: up to {MAX_LEVELS} sort fields have a heading or a footer"));
    }
    if let Some(s) = sort.iter().find(|s| s.untitled && !s.footer) {
        return Err(format!("sorting by `{}`: `untitled` is of its `footer`, which it has none of", s.field));
    }
    if let Some(s) =
        sort.iter().find(|s| s.order.len() > super::MAX_LISTED || s.order.iter().any(|v| v.chars().count() > crate::model::MAX_TEXT))
    {
        return Err(format!("sorting by `{}`: `order` lists up to {} values, each a line of text", s.field, super::MAX_LISTED));
    }
    if let Some(s) = sort.iter().find(|s| s.count && !s.header && !s.footer) {
        return Err(format!("sorting by `{}`: `count` goes with `header` or `footer`, which say it", s.field));
    }
    Ok(())
}

/// What a sort field's groups say with its values: its heading, its kind and its format.
pub(super) type About = (String, Kind, Option<FieldFormat>);

/// The bands of the rows `made`, sorted, where `rows` says which row of the table each came to. `about` tells a sort field's
/// heading, kind and format, and `totals` the totals of some of them, a column each.
pub(super) fn bands(
    sort: &[Sort],
    made: &[std::sync::Arc<Made>],
    rows: &[usize],
    about: &dyn Fn(&str) -> About,
    totals: &dyn Fn(&[std::sync::Arc<Made>]) -> Vec<Value>,
) -> Vec<Band> {
    let Some(end) = rows.last().map(|r| r + 1) else { return Vec::new() };
    let named: Vec<_> = sort.iter().map(|s| if s.header || s.footer { about(&s.field) } else { Default::default() }).collect();
    let band = |level: usize, from: usize, to: usize, footer: bool| -> Option<Band> {
        let (s, (field, kind, format), of) = (sort.get(level)?, named.get(level)?, made.get(from..to)?);
        Some(Band {
            before: if footer { rows.get(to).copied().unwrap_or(end) } else { *rows.get(from)? },
            from: *rows.get(from)?,
            footer,
            level,
            field: field.clone(),
            kind: *kind,
            format: format.clone(),
            value: of.first()?.heads.get(level).cloned().unwrap_or(Value::Null),
            blank: false,
            within: None,
            untitled: footer && s.untitled,
            count: of.len(),
            counted: s.count,
            cells: if footer { totals(of) } else { Vec::new() },
        })
    };
    // Where each level's group ends: at the first row that differs in its field or in one before it.
    let last = sort.len();
    let mut starts = vec![0usize; last];
    let mut ends: Vec<Vec<usize>> = vec![Vec::new(); last];
    for i in 1..=made.len() {
        let changed = match (made.get(i - 1), made.get(i)) {
            (Some(a), Some(b)) => a.keys.iter().zip(&b.keys).position(|(a, b)| a.order(b) != std::cmp::Ordering::Equal).unwrap_or(last),
            _ => 0,
        };
        ends.iter_mut().skip(changed).for_each(|e| e.push(i));
    }
    let mut out = Vec::new();
    let mut next = vec![0usize; last];
    for i in 0..=made.len() {
        // The footers of the groups that end here, the innermost first; then the headings of those that start, the outermost first.
        let mut blank = None;
        for level in (0..last).rev() {
            let Some(from) = starts.get(level).copied().filter(|from| *from < i) else { continue };
            if ends.get(level).and_then(|e| e.get(*next.get(level)?)) != Some(&i) {
                continue;
            }
            if sort.get(level).is_some_and(|s| s.footer) {
                out.extend(band(level, from, i, true));
            }
            if i < made.len() && sort.get(level).is_some_and(|s| s.blank) {
                blank = band(level, from, i, true).map(|b| Band { footer: false, blank: true, counted: false, cells: Vec::new(), ..b });
            }
            if let (Some(start), Some(n)) = (starts.get_mut(level), next.get_mut(level)) {
                (*start, *n) = (i, *n + 1);
            }
        }
        out.extend(blank);
        for (level, _) in sort.iter().enumerate().filter(|(_, s)| s.header) {
            if i < made.len()
                && starts.get(level) == Some(&i)
                && let Some(to) = ends.get(level).and_then(|e| e.get(*next.get(level)?))
            {
                out.extend(band(level, i, *to, false));
            }
        }
    }
    out
}

/// What `band` says, in the project's language: its group's value, a number's or a yes or no's after its field's name; a
/// footer's after the word for a total; and how many it is of, where it says so or has nothing else to say.
pub fn said(m: &Model, band: &Band) -> String {
    if band.blank || band.within.is_some() {
        return String::new();
    }
    let sums = band.cells.iter().any(|v| !v.is_null());
    if band.untitled {
        return if band.counted || !sums { band.count.to_string() } else { String::new() };
    }
    let word = |w: &'static str| m.language.word(w).to_string();
    let show =
        Show { units: m.units, display: &m.display, decimals: m.decimals, show_units: true, signs: m.signs.clone(), rounding: m.rounding };
    let empty = band.value.is_null() || band.value.as_str() == Some("");
    let value = if empty {
        format!("{}: {}", super::belongs::said(&band.field, |w| m.language.word(w).to_string()), word(bimcraft_i18n::msg!("none")))
    } else {
        let value = super::shown_formatted(show, band.kind, band.format.as_ref(), &band.value);
        let value = if band.value.is_boolean() { m.language.word(&value).to_string() } else { value };
        if band.kind == Kind::Text {
            value
        } else {
            format!("{}: {value}", super::belongs::said(&band.field, |w| m.language.word(w).to_string()))
        }
    };
    let named = if band.footer { format!("{} {value}", word(bimcraft_i18n::msg!("Total"))) } else { value };
    if band.counted || (band.footer && !sums) { format!("{named} ({})", band.count) } else { named }
}

/// A band as a row of cells: what it says in the first that has no total of its own.
pub fn row(m: &Model, columns: &[Column], band: &Band) -> Vec<Value> {
    let mut out: Vec<Value> = (0..columns.len()).map(|i| band.cells.get(i).cloned().unwrap_or(Value::Null)).collect();
    let says = said(m, band);
    if let Some(free) = out.iter_mut().find(|v| v.is_null()).filter(|_| !says.is_empty()) {
        *free = Value::String(says);
    }
    out
}

/// The table with its bands as rows of no element, as a file has it.
pub fn laid_out(m: &Model, sc: &Schedule, mut t: Table) -> Table {
    if t.bands.is_empty() {
        return t;
    }
    if sc.calculate == super::Calculate::Shown {
        for b in t.bands.iter_mut().filter(|b| b.within.is_none()) {
            for (v, c) in b.cells.iter_mut().zip(&t.columns) {
                *v = super::as_shown(m, c.kind, c.format.as_ref(), std::mem::take(v));
            }
        }
    }
    let lines = t.lines();
    let (mut rows, mut ids): (Vec<Vec<Value>>, Vec<Vec<Id>>) = (Vec::with_capacity(lines.len()), Vec::with_capacity(lines.len()));
    for line in lines {
        let (row, of) = match line {
            Line::Row(r) => (t.rows.get_mut(r).map(std::mem::take), t.ids.get_mut(r).map(std::mem::take)),
            Line::Band(b) => (t.bands.get(b).map(|b| self::row(m, &t.columns, b)), None),
        };
        rows.push(row.unwrap_or_default());
        ids.push(of.unwrap_or_default());
    }
    Table { rows, ids, bands: Vec::new(), ..t }
}
