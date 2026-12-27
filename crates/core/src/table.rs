//! Table annotations: arbitrary tables, legends and numbered note blocks on a sheet or in a view.
//!
//! A table is an element of its own, not a schedule: its cells are literals or sources (a project
//! parameter, a schedule's total, a formula), so it also holds what the model has no category for.
//! A legend is a table of a category's types with a sample beside each name; a note block is a
//! numbered list in one column. All three are drawn by `draw` in paper millimetres, on a sheet or
//! in a view, and picked as the element that owns them.

use std::collections::BTreeMap;

use serde::de::Deserializer;
use serde::ser::{SerializeStruct, Serializer};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::geom::P2;
use crate::model::{Element, Guid, MAX_COORD, MAX_TEXT, Model};
use crate::pen::Pen;
use crate::render::{Drawing, INK, Prim, Rgb};
use crate::{font, schedule, sheet};

/// The most columns, rows and merges one table holds.
pub const MAX_COLUMNS: usize = 64;
pub const MAX_ROWS: usize = 1000;
pub const MAX_MERGES: usize = 1000;
/// The most characters one cell holds.
pub const MAX_CELL: usize = 1024;
/// The most items a note block holds.
pub const MAX_ITEMS: usize = 500;

/// What a table annotation is: a table of its own, a legend of types, or a numbered note block.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TableKind {
    #[default]
    Table,
    Legend,
    Notes,
}

impl TableKind {
    pub fn category(self) -> &'static str {
        match self {
            TableKind::Table => "table",
            TableKind::Legend => "legend",
            TableKind::Notes => "notes",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            TableKind::Table => "TextTable",
            TableKind::Legend => "legend",
            TableKind::Notes => "note block",
        }
    }

    fn is_table(&self) -> bool {
        *self == TableKind::Table
    }
}

/// How a cell's text stands in its column.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

/// A table's column: its heading, its width in paper mm (0: as wide as its widest cell) and its alignment.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Column {
    pub heading: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub width: f64,
    #[serde(default, skip_serializing_if = "Align::is_left")]
    pub align: Align,
}

impl Align {
    fn is_left(&self) -> bool {
        *self == Align::Left
    }
}

/// A cell: text as it is, or a value worked out from the model.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cell {
    pub value: String,
    pub source: Option<CellSource>,
}

impl Cell {
    pub fn literal(value: impl Into<String>) -> Cell {
        Cell { value: value.into(), source: None }
    }

    pub fn sourced(value: impl Into<String>, source: CellSource) -> Cell {
        Cell { value: value.into(), source: Some(source) }
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum CellRepr {
    Text(String),
    Sourced(Sourced),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sourced {
    #[serde(default)]
    value: String,
    source: CellSource,
}

impl<'de> Deserialize<'de> for Cell {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Cell, D::Error> {
        match CellRepr::deserialize(d)? {
            CellRepr::Text(value) => Ok(Cell::literal(value)),
            CellRepr::Sourced(Sourced { value, source }) => Ok(Cell::sourced(value, source)),
        }
    }
}

impl Serialize for Cell {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match &self.source {
            None => s.serialize_str(&self.value),
            Some(source) => {
                let mut o = s.serialize_struct("Cell", 2)?;
                o.serialize_field("value", &self.value)?;
                o.serialize_field("source", source)?;
                o.end()
            }
        }
    }
}

/// Where a cell's value comes from: a project parameter, a schedule's field or total, or a formula.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum CellSource {
    Parameter(ParameterSource),
    Schedule(ScheduleSource),
    Formula(FormulaSource),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParameterSource {
    pub parameter: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScheduleSource {
    pub schedule: String,
    pub field: String,
    /// Sum the field's column; without it, the first row's value.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub total: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FormulaSource {
    pub formula: String,
}

/// A cell merged with the cells to its right: `span` columns from `col` in `row`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Merge {
    pub row: usize,
    pub col: usize,
    #[serde(default = "one")]
    pub span: usize,
}

fn one() -> usize {
    1
}

/// How a table is ruled and lettered: heights and line weights are paper millimetres and pens.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TableStyle {
    /// Capitals' height, mm.
    #[serde(default = "default_text_height", skip_serializing_if = "is_default_text_height")]
    pub text_height: f64,
    /// The heading row's least height, mm; 0, as tall as its text needs.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub heading_height: f64,
    /// The first data row's least height, mm; 0, as tall as its text needs.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub first_row_height: f64,
    /// Every later row's least height, mm; 0, as tall as its text needs.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub row_height: f64,
    /// The title's capitals, mm.
    #[serde(default = "default_title_height", skip_serializing_if = "is_default_title_height")]
    pub title_height: f64,
    /// The title row's least height, mm; 0, the band its title's lettering makes.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub title_row_height: f64,
    /// The pen of the table's frame and the rule under its headings.
    #[serde(default = "default_heading_pen", skip_serializing_if = "is_default_heading_pen")]
    pub heading_pen: Pen,
    /// Shade the heading row a light grey.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub heading_fill: bool,
}

fn default_text_height() -> f64 {
    2.5
}
fn is_default_text_height(v: &f64) -> bool {
    *v == default_text_height()
}
fn default_title_height() -> f64 {
    3.5
}
fn is_default_title_height(v: &f64) -> bool {
    *v == default_title_height()
}
fn default_heading_pen() -> Pen {
    Pen::MEDIUM
}
fn is_default_heading_pen(p: &Pen) -> bool {
    *p == default_heading_pen()
}

impl Default for TableStyle {
    fn default() -> TableStyle {
        TableStyle {
            text_height: default_text_height(),
            heading_height: 0.0,
            first_row_height: 0.0,
            row_height: 0.0,
            title_height: default_title_height(),
            title_row_height: 0.0,
            heading_pen: default_heading_pen(),
            heading_fill: false,
        }
    }
}

impl TableStyle {
    fn is_default(s: &TableStyle) -> bool {
        *s == TableStyle::default()
    }

    /// The height a line of text takes, mm: its capitals and the space above and below.
    fn line(&self) -> f64 {
        (self.text_height * 1.45).max(3.0)
    }

    fn padding(&self) -> f64 {
        (self.text_height * 0.5).max(1.0)
    }
}

/// A table, a legend or a note block in `view` (a sheet or a plan, section or elevation), its top
/// left corner `at` in that view's terms.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Table {
    pub view: Guid,
    pub at: P2,
    #[serde(default, skip_serializing_if = "TableKind::is_table")]
    pub kind: TableKind,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub columns: Vec<Column>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<Vec<Cell>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub merges: Vec<Merge>,
    #[serde(default, skip_serializing_if = "TableStyle::is_default")]
    pub style: TableStyle,
    /// A heading over the table.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// A legend's category, as elements name theirs (`wall`, `door`); `of` in a file, so it doesn't
    /// take the element's own `category` tag.
    #[serde(rename = "of", default, skip_serializing_if = "String::is_empty")]
    pub category: String,
    /// A legend's types; none, every type of its category.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub types: Vec<String>,
    /// A note block's items, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<String>,
    /// The width a note block wraps at, or a table's asked width, mm; 0, as wide as the cells need.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub width: f64,
}

impl Table {
    /// Whether `cell` is blank, so a table of literals with empty cells still reads as asked.
    pub fn is_blank(&self) -> bool {
        self.rows.iter().flatten().all(|c| c.value.trim().is_empty() && c.source.is_none())
    }
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

/// What a table shows: its headings, its rows as text, its column widths, and its title's band, all
/// in paper millimetres.
pub struct Shown {
    pub headings: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub widths: Vec<f64>,
    pub title_height: f64,
    pub legend: bool,
}

/// A table as it reads now: each source worked out from the model, then each formula over the
/// columns' totals. Nothing is stored back: a drawing always reads the model as it is.
pub fn shown(m: &Model, t: &Table) -> Shown {
    let source_rows: Vec<Vec<Cell>> =
        if t.kind == TableKind::Legend && t.rows.is_empty() { legend_rows(m, &t.category, &t.types, &t.columns) } else { t.rows.clone() };
    let mut rows: Vec<Vec<String>> = source_rows
        .iter()
        .map(|r| {
            (0..t.columns.len().max(r.len()))
                .map(|i| {
                    r.get(i).map_or_else(String::new, |c| match &c.source {
                        None => c.value.clone(),
                        Some(CellSource::Parameter(p)) => parameter(m, &p.parameter),
                        Some(CellSource::Schedule(s)) => schedule_cell(m, s, m.sheet(t.view).and_then(|_| m.elements.id(t.view))),
                        // A formula waits for every column's total below.
                        Some(CellSource::Formula(_)) => String::new(),
                    })
                })
                .collect()
        })
        .collect();
    if t.kind == TableKind::Notes && !t.items.is_empty() {
        rows = t.items.iter().enumerate().map(|(i, item)| vec![format!("{}. {item}", i + 1)]).collect();
    }
    let columns = if t.kind == TableKind::Notes { 1 } else { t.columns.len().max(rows.iter().map(Vec::len).max().unwrap_or(0)) };
    let mut headings: Vec<String> = if t.kind == TableKind::Notes {
        Vec::new()
    } else {
        (0..columns).map(|i| t.columns.get(i).map_or_else(String::new, |c| c.heading.clone())).collect()
    };
    if t.kind == TableKind::Legend && headings.is_empty() {
        headings = vec!["Type".to_string(), "Thickness".to_string()];
    }
    let title_height = if t.title.trim().is_empty() {
        0.0
    } else if t.style.title_row_height > 0.0 {
        t.style.title_row_height
    } else {
        t.style.title_height * 1.9
    };
    // The totals formulas read: each column's numbers added up.
    let mut totals: BTreeMap<String, f64> = BTreeMap::new();
    for (i, heading) in headings.iter().enumerate() {
        let sum: f64 = rows
            .iter()
            .filter_map(|r| r.get(i))
            .filter_map(|v| v.replace([' ', '\u{a0}'], "").replace(',', ".").trim().parse::<f64>().ok())
            .sum();
        totals.insert(heading.clone(), sum);
        totals.insert(heading.to_lowercase(), sum);
    }
    for (r, row) in t.rows.iter().enumerate() {
        for (c, cell) in row.iter().enumerate() {
            if let Some(CellSource::Formula(f)) = &cell.source
                && let Some(text) = rows.get_mut(r).and_then(|row| row.get_mut(c))
            {
                *text = eval(&f.formula, &totals).map_or_else(String::new, number);
            }
        }
    }
    // Widths: what a column asks, or as wide as its heading and cells.
    let pad = t.style.padding();
    let mut widths: Vec<f64> = (0..columns)
        .map(|i| {
            let asked = t.columns.get(i).map_or(0.0, |c| c.width);
            if asked > 0.0 {
                asked
            } else {
                let widest = headings
                    .get(i)
                    .into_iter()
                    .chain(rows.iter().filter_map(|r| r.get(i)))
                    .map(|s| text_width(s, t.style.text_height))
                    .fold(0.0, f64::max);
                (widest + 2.0 * pad).max(12.0)
            }
        })
        .collect();
    if t.kind == TableKind::Legend
        && let Some(first) = widths.first_mut()
    {
        *first += 9.0;
        // As wide as its title at least: a legend of names alone may be narrower.
        let total: f64 = widths.iter().sum();
        let title = text_width(&t.title, t.style.title_height) + 2.0 * pad;
        if let Some(first) = widths.first_mut().filter(|_| title > total) {
            *first += title - total;
        }
    }
    if t.width > 0.0 && columns == 1 {
        widths[0] = t.width;
    } else if t.width > 0.0 && !widths.is_empty() {
        let total: f64 = widths.iter().sum();
        if total > 0.0 {
            let k = t.width / total;
            widths.iter_mut().for_each(|w| *w = (*w * k).max(8.0));
        }
    }
    Shown { headings, rows, widths, title_height, legend: t.kind == TableKind::Legend }
}

/// The width `text` takes at `height` mm, mm.
fn text_width(text: &str, height: f64) -> f64 {
    f64::from(font::width(text, (height * sheet::DENSITY) as f32)) / sheet::DENSITY
}

/// A project parameter's value, as a project's information holds it.
fn parameter(m: &Model, name: &str) -> String {
    let Some((_, info)) = m.project_info() else { return String::new() };
    if name.eq_ignore_ascii_case("Project Name") {
        return m.name.clone();
    }
    if let Some(v) = info.params.get(name) {
        return text_of(v);
    }
    if let Some((key, _)) = crate::project_info::FIELDS.iter().find(|(_, label)| label.eq_ignore_ascii_case(name)) {
        return info.get(key).unwrap_or_default().to_string();
    }
    String::new()
}

fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        Value::Bool(b) => (if *b { "Yes" } else { "No" }).to_string(),
        v => v.to_string(),
    }
}

/// A schedule field's value: its total over the rows, or its first row's; for a table on sheet `on`, as the schedule reads there.
fn schedule_cell(m: &Model, s: &ScheduleSource, on: Option<crate::model::Id>) -> String {
    let Some(id) = schedule::named(m, &s.schedule) else { return String::new() };
    let Some(Element::Schedule(sc)) = m.elements.get(id) else { return String::new() };
    let Ok(t) = schedule::table_on(m, sc, on) else { return String::new() };
    let bare = |h: &str| h.split(" (").next().unwrap_or_default().to_string();
    let Some(i) = t.columns.iter().position(|c| c.heading == s.field || bare(&c.heading) == bare(&s.field)) else { return String::new() };
    let kind = t.columns[i].kind;
    if s.total {
        // Its groups' totals would count their rows twice.
        let own = t.rows.iter().enumerate().filter(|(r, _)| !t.is_footer(*r));
        let sum: f64 = own.filter_map(|(_, r)| r.get(i)).filter_map(Value::as_f64).sum();
        return schedule::shown_to(m.units, m.decimals, kind, &json!(sum));
    }
    let Some(v) = t.rows.first().and_then(|r| r.get(i)) else { return String::new() };
    schedule::shown_to(m.units, m.decimals, kind, v)
}

/// `n` as a table writes it: a whole number without a decimal point, else to two places.
fn number(n: f64) -> String {
    if !n.is_finite() {
        return String::new();
    }
    let text = if (n - n.round()).abs() < 1e-9 { format!("{}", n.round()) } else { format!("{n:.2}") };
    if text == "-0" { "0".to_string() } else { text }
}

/// A formula's value: numbers, the four operations and parentheses, with `{Column}` as that
/// column's total. None when it doesn't read as one.
pub fn eval(formula: &str, totals: &BTreeMap<String, f64>) -> Option<f64> {
    struct Parser<'a> {
        s: &'a [u8],
        i: usize,
        totals: &'a BTreeMap<String, f64>,
    }
    impl Parser<'_> {
        fn space(&mut self) {
            while self.s.get(self.i).is_some_and(u8::is_ascii_whitespace) {
                self.i += 1;
            }
        }
        fn peek(&mut self) -> Option<u8> {
            self.space();
            self.s.get(self.i).copied()
        }
        fn expr(&mut self) -> Option<f64> {
            let mut v = self.term()?;
            loop {
                match self.peek() {
                    Some(b'+') => {
                        self.i += 1;
                        v += self.term()?;
                    }
                    Some(b'-') => {
                        self.i += 1;
                        v -= self.term()?;
                    }
                    _ => return Some(v),
                }
            }
        }
        fn term(&mut self) -> Option<f64> {
            let mut v = self.factor()?;
            loop {
                match self.peek() {
                    Some(b'*') | Some(b'x') | Some(b'X') => {
                        self.i += 1;
                        v *= self.factor()?;
                    }
                    Some(b'/') => {
                        self.i += 1;
                        let d = self.factor()?;
                        if d.abs() < f64::EPSILON {
                            return None;
                        }
                        v /= d;
                    }
                    _ => return Some(v),
                }
            }
        }
        fn factor(&mut self) -> Option<f64> {
            self.space();
            if self.peek() == Some(b'-') {
                self.i += 1;
                return self.factor().map(|v| -v);
            }
            match self.peek()? {
                b'(' => {
                    self.i += 1;
                    let v = self.expr()?;
                    if self.peek()? != b')' {
                        return None;
                    }
                    self.i += 1;
                    Some(v)
                }
                b'{' => {
                    self.i += 1;
                    let start = self.i;
                    while self.s.get(self.i).is_some_and(|c| *c != b'}') {
                        self.i += 1;
                    }
                    if self.s.get(self.i) != Some(&b'}') {
                        return None;
                    }
                    let name = std::str::from_utf8(self.s.get(start..self.i)?).ok()?.trim().to_string();
                    self.i += 1;
                    Some(self.totals.get(&name).or_else(|| self.totals.get(&name.to_lowercase())).copied().unwrap_or(0.0))
                }
                b'0'..=b'9' | b'.' => {
                    let start = self.i;
                    while self.s.get(self.i).is_some_and(|c| c.is_ascii_digit() || *c == b'.') {
                        self.i += 1;
                    }
                    std::str::from_utf8(self.s.get(start..self.i)?).ok()?.parse().ok()
                }
                _ => None,
            }
        }
    }
    let mut p = Parser { s: formula.as_bytes(), i: 0, totals };
    let v = p.expr()?;
    p.space();
    (p.i == p.s.len() && v.is_finite()).then_some(v)
}

/// The rows of a legend: each type's name in the first column, then the columns asked for
/// (`Thickness`, `Width`, `Height`, `Size`, `Material`).
pub fn legend_rows(m: &Model, category: &str, types: &[String], columns: &[Column]) -> Vec<Vec<Cell>> {
    let names: Vec<String> = if types.is_empty() {
        m.type_names(category).into_iter().map(String::from).collect()
    } else {
        types.iter().filter(|t| m.type_names(category).iter().any(|n| n == &t.as_str())).cloned().collect()
    };
    names
        .into_iter()
        .map(|name| {
            let mut row = vec![Cell::literal(name.clone())];
            for c in columns.iter().skip(1) {
                row.push(Cell::literal(type_value(m, category, &name, &c.heading)));
            }
            row
        })
        .collect()
}

/// Whether types of `category` have a thickness, so a legend of them has it to list.
pub fn has_thickness(category: &str) -> bool {
    matches!(crate::commands::category(category).as_str(), "wall" | "floor" | "hardscape" | "roof" | "ceiling" | "toposolid")
}

/// What type `name` of `category` says of `field`.
fn type_value(m: &Model, category: &str, name: &str, field: &str) -> String {
    let field = field.to_lowercase();
    let cat = crate::commands::category(category);
    let length = |v: f64| m.units.length_to(v, m.decimals);
    if field.contains("name") || field.contains("type") {
        return name.to_string();
    }
    if field.contains("thick") {
        let t = match cat.as_str() {
            "wall" => m.types.wall.get(name).map(|t| t.thickness),
            "floor" | "hardscape" => m.types.floor.get(name).map(|t| t.thickness),
            "roof" => m.types.roof.get(name).map(|t| t.thickness),
            "ceiling" => m.types.ceiling.get(name).map(|t| t.thickness),
            "toposolid" => m.types.toposolid.get(name).map(|t| t.thickness),
            _ => None,
        };
        return t.map_or_else(String::new, length);
    }
    if field.contains("width") || field.contains("height") || field.contains("size") {
        let Some((w, h)) = (match cat.as_str() {
            "door" => m.types.door.get(name).map(|t| (t.width, t.height)),
            "window" => m.types.window.get(name).map(|t| (t.width, t.height)),
            "column" => m.types.column.get(name).map(|t| (t.width, t.depth)),
            "structuralcolumn" => m.types.structural_column.get(name).map(|t| (t.width, t.depth)),
            "footing" => m.types.footing.get(name).map(|t| (t.width, t.depth)),
            run if crate::model::RUN_CATEGORIES.contains(&run) => {
                m.types.runs.get(run).and_then(|r| r.get(name)).map(|t| (t.width, t.depth))
            }
            _ => None,
        }) else {
            return String::new();
        };
        return match (Some(w), Some(h)) {
            (Some(w), Some(_h)) if field.contains("width") => length(w),
            (Some(_), Some(h)) if field.contains("height") => length(h),
            (Some(w), Some(h)) => format!("{} × {}", length(w), length(h)),
            _ => String::new(),
        };
    }
    if field.contains("material") {
        return m.types.runs.get(&cat).and_then(|r| r.get(name)).map(|t| t.material.clone()).unwrap_or_default();
    }
    String::new()
}

/// The categories of a legend of a view's own colours, in place of a category's types: its analysis' and its irrigation's.
pub const VIEW_LEGENDS: [&str; 2] = [crate::site::colours::LEGEND, crate::irrigation::colours::LEGEND];

fn of_view(t: &Table) -> bool {
    VIEW_LEGENDS.contains(&t.category.as_str())
}

/// Legend `t` of a view's colours, its category saying which, made of what that view shows now: a row a band, its colour in
/// `types` beside it, headed by what is analysed. False where the view has none.
pub fn analysis_legend(m: &Model, t: &mut Table, view: crate::ids::Guid) -> bool {
    let (title, rows, colors) = if t.category == crate::irrigation::colours::LEGEND {
        let Some(by) = crate::graphics::graphics_of(m, view).and_then(|g| g.irrigation_colors) else { return false };
        let key = crate::irrigation::colours::colours(m, by).key;
        if key.is_empty() {
            return false;
        }
        let (rows, colors) = key.into_iter().map(|(name, [r, g, b])| (name, format!("#{r:02x}{g:02x}{b:02x}"))).unzip();
        (by.title(), rows, colors)
    } else {
        let Some((kind, rows, colors)) = crate::site::colours::legend(m, view) else { return false };
        (kind.title(), rows, colors)
    };
    t.columns = vec![Column { heading: m.language.word(title).to_string(), ..Column::default() }];
    t.rows = rows.into_iter().map(|r| vec![Cell::literal(r)]).collect();
    t.types = colors;
    t.merges.clear();
    true
}

/// Each legend of a view's colours placed in `view`, listing them as they are now.
pub fn refresh_analysis_legends(m: &mut Model, view: crate::model::Id) {
    let guid = m.guid(view);
    let legends: Vec<(crate::model::Id, Table)> = m
        .elements
        .iter()
        .filter_map(|(id, e)| match e {
            Element::Table(t) if t.kind == TableKind::Legend && of_view(t) && t.view == guid => Some((*id, t.clone())),
            _ => None,
        })
        .collect();
    for (id, mut t) in legends {
        if analysis_legend(m, &mut t, guid) {
            m.elements.insert(id, Element::Table(t));
        }
    }
}

/// A legend's rows made again from its category's types.
pub fn refresh(m: &Model, t: &mut Table) -> Result<(), String> {
    match t.kind {
        TableKind::Legend if of_view(t) => {
            let view = t.view;
            analysis_legend(m, t, view);
        }
        TableKind::Legend => t.rows = legend_rows(m, &t.category, &t.types, &t.columns),
        TableKind::Notes => {
            t.rows = t.items.iter().enumerate().map(|(i, item)| vec![Cell::literal(format!("{}. {item}", i + 1))]).collect()
        }
        TableKind::Table => {}
    }
    check(m, t)
}

/// What is wrong with a table, said of `who`.
pub fn check(m: &Model, t: &Table) -> Result<(), String> {
    let who = t.kind.name();
    if t.columns.len() > MAX_COLUMNS {
        return Err(format!("{who}: {} columns; a table holds up to {MAX_COLUMNS}", t.columns.len()));
    }
    if t.rows.len() > MAX_ROWS {
        return Err(format!("{who}: {} rows; a table holds up to {MAX_ROWS}", t.rows.len()));
    }
    if t.merges.len() > MAX_MERGES {
        return Err(format!("{who}: {} merges; a table holds up to {MAX_MERGES}", t.merges.len()));
    }
    if t.kind == TableKind::Notes && t.items.len() > MAX_ITEMS {
        return Err(format!("{who}: {} items; a note block holds up to {MAX_ITEMS}", t.items.len()));
    }
    if !(t.style.text_height.is_finite() && t.style.text_height >= 1.0 && t.style.text_height <= 50.0) {
        return Err(format!("{who}: text_height is 1 to 50 mm, not {}", t.style.text_height));
    }
    if !(t.style.title_height.is_finite() && t.style.title_height >= 1.0 && t.style.title_height <= 50.0) {
        return Err(format!("{who}: title_height is 1 to 50 mm, not {}", t.style.title_height));
    }
    for (name, value) in
        [("heading_height", t.style.heading_height), ("first_row_height", t.style.first_row_height), ("row_height", t.style.row_height)]
    {
        if !(value.is_finite() && (0.0..=MAX_COORD).contains(&value)) {
            return Err(format!("{who}: {name} is 0 or a length in mm, not {value}"));
        }
    }
    if !(t.width.is_finite() && (0.0..=MAX_COORD).contains(&t.width)) {
        return Err(format!("{who}: width is 0 or a length in mm, not {}", t.width));
    }
    if !t.style.heading_pen.is_valid() {
        return Err(format!("{who}: heading_pen is a pen 0 to 16, not {}", t.style.heading_pen.0));
    }
    for (i, c) in t.columns.iter().enumerate() {
        if c.heading.chars().count() > MAX_TEXT {
            return Err(format!("{who}: column {}'s heading is too long", i + 1));
        }
        if !(c.width.is_finite() && (0.0..=MAX_COORD).contains(&c.width)) {
            return Err(format!("{who}: column {}'s width is 0 or a length in mm, not {}", i + 1, c.width));
        }
    }
    for (r, row) in t.rows.iter().enumerate() {
        for (c, cell) in row.iter().enumerate() {
            if cell.value.chars().count() > MAX_CELL {
                return Err(format!("{who}: cell {}:{} holds more than {MAX_CELL} characters", r + 1, c + 1));
            }
            match &cell.source {
                Some(CellSource::Parameter(p)) if p.parameter.trim().is_empty() => {
                    return Err(format!("{who}: cell {}:{} names no parameter", r + 1, c + 1));
                }
                Some(CellSource::Schedule(s)) if s.schedule.trim().is_empty() || s.field.trim().is_empty() => {
                    return Err(format!("{who}: cell {}:{} names no schedule or field", r + 1, c + 1));
                }
                Some(CellSource::Formula(f)) if f.formula.trim().is_empty() => {
                    return Err(format!("{who}: cell {}:{} has an empty formula", r + 1, c + 1));
                }
                _ => {}
            }
        }
    }
    for mrg in &t.merges {
        if mrg.row >= t.rows.len() || mrg.col >= t.columns.len() || mrg.span == 0 || mrg.col + mrg.span > t.columns.len() {
            return Err(format!("{who}: merge at row {}, column {} doesn't fit the table", mrg.row + 1, mrg.col + 1));
        }
    }
    if t.kind == TableKind::Legend {
        if t.category.trim().is_empty() {
            return Err(format!("{who}: a legend needs a category"));
        }
        // A legend of analysis colours lists a view's bands, not a category's types.
        if !of_view(t) && m.type_names(&t.category).is_empty() {
            return Err(format!("{who}: there are no types of `{}` to show", t.category));
        }
    }
    if t.kind == TableKind::Notes && t.items.is_empty() && t.rows.is_empty() {
        return Err(format!("{who}: a note block needs items"));
    }
    if t.kind != TableKind::Notes && (t.columns.is_empty() || t.rows.is_empty()) {
        return Err(format!("{who}: a table needs at least one column and one row"));
    }
    Ok(())
}

/// A table's size on paper, mm.
pub fn size(m: &Model, t: &Table) -> (f64, f64) {
    let shown = shown(m, t);
    let width = shown.widths.iter().sum::<f64>().max(if shown.legend { 8.0 } else { 0.0 });
    let height = shown.title_height + row_heights(t, &shown).iter().sum::<f64>();
    (width, height)
}

fn row_heights(t: &Table, sh: &Shown) -> Vec<f64> {
    let mut heights = Vec::new();
    let mut rows: Vec<&Vec<String>> = Vec::new();
    if !sh.headings.is_empty() {
        rows.push(&sh.headings);
    }
    rows.extend(sh.rows.iter());
    let heading_rows = usize::from(!sh.headings.is_empty());
    for (i, row) in rows.iter().enumerate() {
        let mut lines = 1usize;
        for (c, text) in row.iter().enumerate() {
            let width = merge_width(sh, i, c).max(8.0) - 2.0 * t.style.padding();
            lines = lines.max(wrap(text, width, t.style.text_height).len());
        }
        let natural = lines as f64 * t.style.line() + 2.0 * t.style.padding() * 0.5;
        let least = if heading_rows == 1 && i == 0 { t.style.heading_height } else { t.style.row_height };
        heights.push(natural.max(least).max(4.0));
    }
    heights
}

fn merge_width(sh: &Shown, _row: usize, c: usize) -> f64 {
    sh.widths.get(c).copied().unwrap_or(0.0)
}

/// `text` broken into lines that fit `width` mm at `height` mm.
fn wrap(text: &str, width: f64, height: f64) -> Vec<String> {
    if text.is_empty() {
        return vec![String::new()];
    }
    let mut out = Vec::new();
    for line in text.split('\n') {
        let mut now = String::new();
        for word in line.split_whitespace() {
            let candidate = if now.is_empty() { word.to_string() } else { format!("{now} {word}") };
            if !now.is_empty() && text_width(&candidate, height) > width {
                out.push(now);
                now = word.to_string();
            } else {
                now = candidate;
            }
        }
        out.push(now);
    }
    if out.is_empty() { vec![String::new()] } else { out }
}

/// Draw `t` in `d`: its title, its heading, its rows, its rules and a legend's samples.
pub fn draw(d: &mut Drawing, m: &Model, t: &Table) {
    let sh = shown(m, t);
    let heights = row_heights(t, &sh);
    let width: f64 = sh.widths.iter().sum();
    let total = sh.title_height + heights.iter().sum::<f64>();
    let (x, y) = d.view.px(t.at);
    let k = d.px(sheet::DENSITY as f32);
    let origin = (x, y);
    let point = |dx: f64, dy: f64| (origin.0 + dx as f32 * k, origin.1 + dy as f32 * k);
    let rule = |d: &mut Drawing, a: (f32, f32), b: (f32, f32), pen: Pen| {
        d.stroke(vec![a, b], pen, INK, None, false);
    };
    if !t.title.trim().is_empty() {
        let h = (t.style.title_height * sheet::DENSITY) as f32;
        d.text(&t.title, point(width / 2.0, sh.title_height / 2.0), h, INK);
        rule(d, point(0.0, sh.title_height), point(width, sh.title_height), Pen::MEDIUM);
    }
    // The rows, a heading first when there is one.
    let mut rows: Vec<(Vec<String>, bool)> = Vec::new();
    if !sh.headings.is_empty() {
        rows.push((sh.headings.clone(), true));
    }
    rows.extend(sh.rows.iter().cloned().map(|r| (r, false)));
    let mut top = sh.title_height;
    for (i, ((row, heading), height)) in rows.iter().zip(&heights).enumerate() {
        if *heading && t.style.heading_fill {
            let ring = vec![point(0.0, top), point(width, top), point(width, top + height), point(0.0, top + height)];
            d.push(Prim::Fill { rings: vec![ring], color: Rgb(238, 238, 238) });
        }
        let mut left = 0.0;
        let heading_rows = usize::from(!sh.headings.is_empty());
        for (c, (text, cw)) in row.iter().zip(&sh.widths).enumerate() {
            let model_row = if i < heading_rows { usize::MAX } else { i - heading_rows };
            if at_covered(&t.merges, model_row, c) {
                continue;
            }
            let span = t.merges.iter().find(|m| m.row == model_row && m.col == c).map_or(1, |m| m.span);
            let merged: f64 = sh.widths.iter().skip(c).take(span).sum();
            {
                let pad = t.style.padding();
                let h = (t.style.text_height * sheet::DENSITY) as f32;
                let lines = wrap(text, merged - 2.0 * pad, t.style.text_height);
                let line_height = t.style.line();
                let block = lines.len() as f64 * line_height;
                let first = ((*height - block) / 2.0).max(pad * 0.5) + line_height / 2.0;
                for (n, line) in lines.iter().enumerate() {
                    let lw = text_width(line, t.style.text_height);
                    let dy = first + n as f64 * line_height;
                    let mut x = left;
                    if sh.legend && !*heading && c == 0 {
                        // A legend's sample: a small framed patch before the name; the name is
                        // centred in the room that is left after it.
                        let sample = 7.0_f64;
                        // As tall as the row leaves it, in the row's middle.
                        let tall = (sample * 0.7).min(*height - pad).max(1.0);
                        let box_at = (left + pad * 0.5, top + (*height - tall) / 2.0);
                        let ring = [
                            point(box_at.0, box_at.1),
                            point(box_at.0 + sample, box_at.1),
                            point(box_at.0 + sample, box_at.1 + tall),
                            point(box_at.0, box_at.1 + tall),
                        ];
                        // A band's sample is its colour; a type's, its patterns or its layers; of a type with neither, a
                        // framed patch struck through.
                        let band = of_view(t).then(|| t.types.get(model_row).and_then(|c| crate::site::colours::parsed(c))).flatten();
                        if let Some([r, g, b]) = band {
                            d.push(Prim::Fill { rings: vec![ring.to_vec()], color: Rgb(r, g, b) });
                        }
                        let drawn =
                            band.is_some() || row.first().is_some_and(|name| crate::render::type_sample(d, m, &t.category, name, &ring));
                        d.stroke(ring.to_vec(), Pen::FINE, INK, None, true);
                        if !drawn {
                            d.stroke(vec![ring[0], ring[2]], Pen::HAIRLINE, INK, None, false);
                        }
                        let room = (merged - sample - pad).max(lw);
                        x += sample + pad + (room - lw) / 2.0;
                    } else {
                        x += (merged - lw) / 2.0;
                    }
                    d.text(line, point(x + lw / 2.0, top + dy), h, INK);
                }
            }
            if span > 1 {
                left += merged;
            } else {
                left += cw;
            }
        }
        top += height;
    }
    // The frame, the rules under the heading and every row, and the columns.
    let border = point(0.0, 0.0);
    let end = point(width, total);
    d.stroke(vec![border, (end.0, border.1), end, (border.0, end.1)], Pen::HEAVY, INK, None, true);
    let mut top = sh.title_height;
    let heading_rows = usize::from(!sh.headings.is_empty());
    for (i, height) in heights.iter().enumerate() {
        top += height;
        if i + 1 < heights.len() {
            let pen = if i < heading_rows { t.style.heading_pen } else { Pen::FINE };
            rule(d, point(0.0, top), point(width, top), pen);
        }
    }
    // Vertical rules, stopping at a merged cell's span.
    let mut rows: Vec<(Vec<String>, bool)> = Vec::new();
    if !sh.headings.is_empty() {
        rows.push((sh.headings.clone(), true));
    }
    rows.extend(sh.rows.iter().cloned().map(|r| (r, false)));
    let mut top = sh.title_height;
    for (i, ((_, _), height)) in rows.iter().zip(&heights).enumerate() {
        let model_row = if i < heading_rows { usize::MAX } else { i - heading_rows };
        let mut left = 0.0;
        for (c, width) in sh.widths.iter().enumerate().take(sh.widths.len().saturating_sub(1)) {
            left += *width;
            let inside = t.merges.iter().any(|m| m.row == model_row && c >= m.col && c + 1 < m.col + m.span);
            if !inside {
                rule(d, point(left, top), point(left, top + height), Pen::FINE);
            }
        }
        top += height;
    }
}

fn at_covered(merges: &[Merge], row: usize, col: usize) -> bool {
    merges.iter().any(|m| m.row == row && col > m.col && col < m.col + m.span)
}
