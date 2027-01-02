//! Table annotations: arbitrary tables, legends, graphic schedules and numbered note blocks on a sheet or in a view.
//!
//! A table is an element of its own, not a schedule: its cells are literals or sources (a project
//! parameter, a schedule's total, a formula), so it also holds what the model has no category for.
//! A legend is a table of a category's types with a sample beside each name; a graphic schedule is a
//! table of door or window types with each type's front elevation drawn in the first column; a
//! note block is a numbered list in one column. All are drawn by `draw` in paper millimetres, on a
//! sheet or in a view, and picked as the element that owns them.

use std::collections::{BTreeMap, BTreeSet};

use bimcraft_i18n::msg;

use serde::de::Deserializer;
use serde::ser::{SerializeStruct, Serializer};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::geom::P2;
use crate::model::{Element, Guid, MAX_COORD, MAX_TEXT, Model};
use crate::pen::Pen;
use crate::render::{Drawing, INK, Part, Prim, Rgb};
use crate::{font, schedule, sheet};

/// The most columns, rows and merges one table holds.
pub const MAX_COLUMNS: usize = 64;
pub const MAX_ROWS: usize = 1000;
pub const MAX_MERGES: usize = 1000;
/// The most characters one cell holds.
pub const MAX_CELL: usize = 1024;
/// The most items a note block holds.
pub const MAX_ITEMS: usize = 500;
/// A graphic schedule's column width, height of its data rows and padding, paper millimetres.
pub const GRAPHIC_WIDTH: f64 = 32.0;
pub const GRAPHIC_HEIGHT: f64 = 40.0;
pub const GRAPHIC_PAD: f64 = 2.0;
/// The range a graphic schedule's own column width may ask for, paper millimetres.
pub const MIN_GRAPHIC_WIDTH: f64 = 8.0;
pub const MAX_GRAPHIC_WIDTH: f64 = 500.0;
/// The most wall a graphic schedule shows on each side of an opening, millimetres of the model.
pub const MAX_WALL_AROUND: f64 = 3000.0;
/// The tone of that wall.
pub const WALL_TONE: Rgb = Rgb(217, 217, 217);
/// The most line segments a type's elevation may hold before it falls back to its clear opening.
pub const MAX_GRAPHIC_SEGMENTS: usize = 20_000;
/// The graphic schedule's columns of data, as stored in `Column::heading`.
pub const GRAPHIC_SCHEDULE_COLUMNS: [&str; 6] = ["Type", "Family", "Width", "Height", "Sill", "Operation"];

/// What a graphic schedule draws in its first column: the type's front elevation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Graphic {
    Elevation,
}

impl Graphic {
    pub fn name(self) -> &'static str {
        match self {
            Graphic::Elevation => "elevation",
        }
    }
}

/// A type's front elevation: vector lines in millimetres in the family's x–z plane (x along the wall from the middle
/// of the opening, z up from its bottom), with the box round them.
#[derive(Clone, Debug, PartialEq)]
pub struct TypeGraphic {
    /// `[xmin, zmin, xmax, zmax]`, mm.
    pub bounds: [f64; 4],
    /// Polylines of at least two points each, mm.
    pub lines: Vec<Vec<P2>>,
}

/// The piece of wall a graphic schedule shows round a type's elevation, in the elevation's own millimetres.
#[derive(Clone, Debug, PartialEq)]
pub struct WallPiece {
    /// `[xmin, zmin, xmax, zmax]`: as far past the opening as was asked, a door's ending at the floor.
    pub bounds: [f64; 4],
    /// The opening's outlines in the wall: its host-cutting voids', or its width by its height.
    pub holes: Vec<Vec<P2>>,
    /// The family's faces that reach past the opening, its casing or its sill, which hide the wall behind them.
    pub covers: Vec<Vec<P2>>,
    /// Whether the wall stands on the floor: a door's.
    pub floor: bool,
}

/// A graphic legend: one door's or one window's front elevation, placed in a drafting view at its actual size in the
/// view's millimetres (not a table). `at` is the family's origin in the front elevation, the middle of the opening's
/// bottom; x and z of the elevation are added to it. An optional title is lettered below it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GraphicLegend {
    pub view: Guid,
    pub at: P2,
    /// `door` or `window`, stored as `of` in the file (`category` is the element's tag).
    #[serde(rename = "of")]
    pub category: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub family: Option<String>,
    #[serde(rename = "type")]
    pub type_name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// The font of its title (`text::families()`): empty, BIMCraft Lettering, as drawings lettered before.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title_font: String,
}

/// A door or window type a Graphic Schedule lists: of a family, or one of the project's own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpeningRef {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub family: Option<String>,
    #[serde(rename = "type")]
    pub type_name: String,
}

/// The type of `category` a graphic legend or a graphic schedule shows, given to `f` as what names it.
fn opening_names(
    category: &str,
    family: &mut Option<String>,
    type_name: &mut String,
    f: &mut dyn FnMut(&crate::library::Kind, &mut String),
) {
    match family {
        Some(family) => crate::library::family_and_type(family, type_name, f),
        None => f(&crate::library::Kind::Type(crate::commands::category(category)), type_name),
    }
}

impl GraphicLegend {
    /// The type it shows, given to `f` ([`crate::names`]).
    pub(crate) fn names_mut(&mut self, f: &mut dyn FnMut(&crate::library::Kind, &mut String)) {
        let GraphicLegend { view: _, at: _, category, family, type_name, title: _, title_font: _ } = self;
        opening_names(category, family, type_name, f);
    }
}

/// A Graphic Schedule's content: a table of door or window types with their front elevations, held by a Schedule view
/// in the Project Browser and placed on a sheet with `place` as any schedule is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GraphicSchedule {
    /// `door` or `window`.
    #[serde(rename = "of")]
    pub category: String,
    /// Its types, in its rows' order; none, every type of the category.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub types: Vec<OpeningRef>,
    /// Its columns: the elevation first, then the data columns.
    pub columns: Vec<Column>,
    #[serde(default, skip_serializing_if = "TableStyle::is_default")]
    pub style: TableStyle,
    /// A heading over the table.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// The table's asked width, mm; 0, as wide as the cells need.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub width: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub merges: Vec<Merge>,
    /// How much wall to show on each side of each opening, millimetres of the model; 0, none.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub wall_around: f64,
}

impl GraphicSchedule {
    /// The types it lists, given to `f` ([`crate::names`]).
    pub(crate) fn names_mut(&mut self, f: &mut dyn FnMut(&crate::library::Kind, &mut String)) {
        let GraphicSchedule { category, types, columns: _, style: _, title: _, width: _, merges: _, wall_around: _ } = self;
        for t in types {
            opening_names(category, &mut t.family, &mut t.type_name, f);
        }
    }

    /// The table annotation this schedule draws as: of the Graphic Schedule kind, with its elevations.
    pub fn table(&self, m: &Model) -> Table {
        let there = if self.types.is_empty() { Vec::new() } else { opening_types(m, &self.category) };
        let label = |t: &OpeningRef| {
            there
                .iter()
                .find(|e| e.family == t.family && e.type_name == t.type_name)
                .map_or_else(|| t.type_name.clone(), |e| e.label.clone())
        };
        Table {
            view: Guid::default(),
            at: P2(0.0, 0.0),
            kind: TableKind::GraphicSchedule,
            columns: self.columns.clone(),
            rows: Vec::new(),
            merges: self.merges.clone(),
            style: self.style.clone(),
            title: self.title.clone(),
            category: self.category.clone(),
            types: self.types.iter().map(label).collect(),
            items: Vec::new(),
            width: self.width,
            graphic: Some(Graphic::Elevation),
            wall_around: self.wall_around,
        }
    }

    /// The graphic schedule a table annotation holds, for editing one made before it was a schedule view.
    pub fn from_table(m: &Model, t: &Table) -> GraphicSchedule {
        let types = if t.types.is_empty() { Vec::new() } else { select_opening_types(m, &t.category, &t.types).unwrap_or_default() };
        GraphicSchedule {
            category: t.category.clone(),
            types: types.into_iter().map(OpeningTypeEntry::named).collect(),
            columns: t.columns.clone(),
            style: t.style.clone(),
            title: t.title.clone(),
            width: t.width,
            merges: t.merges.clone(),
            wall_around: t.wall_around,
        }
    }
}

/// What a table annotation is: a table of its own, a legend of types, a graphic schedule of doors or windows, or a
/// numbered note block.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TableKind {
    #[default]
    Table,
    Legend,
    Notes,
    /// A graphic schedule table; `graphiclelegend` is the earlier name of the same kind, kept for files saved then.
    #[serde(alias = "graphiclelegend")]
    GraphicSchedule,
}

impl TableKind {
    pub fn category(self) -> &'static str {
        match self {
            TableKind::Table => "table",
            TableKind::Legend => "legend",
            TableKind::Notes => "notes",
            TableKind::GraphicSchedule => "graphicschedule",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            TableKind::Table => "TextTable",
            TableKind::Legend => "legend",
            TableKind::Notes => "note block",
            TableKind::GraphicSchedule => "graphic schedule",
        }
    }

    fn is_table(&self) -> bool {
        *self == TableKind::Table
    }
}

/// The canonical key of a graphic schedule's data column, from its heading in any case or its localized name.
pub fn graphic_schedule_column(heading: &str, language: crate::language::Language) -> Option<&'static str> {
    let h = heading.trim();
    GRAPHIC_SCHEDULE_COLUMNS.iter().copied().find(|key| key.eq_ignore_ascii_case(h) || language.word(key).eq_ignore_ascii_case(h))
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
    /// A graphic schedule data column's own heading, shown instead of the localized default of its `heading` key.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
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
    /// What a graphic schedule draws in its first column; none for another table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub graphic: Option<Graphic>,
    /// How much wall a graphic schedule shows on each side of each opening, millimetres of the model; 0, none.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub wall_around: f64,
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
/// in paper millimetres. A graphic schedule's rows also carry the elevation of each row's type.
pub struct Shown {
    pub headings: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub widths: Vec<f64>,
    pub title_height: f64,
    pub legend: bool,
    pub graphic_schedule: bool,
    pub graphics: Vec<Option<TypeGraphic>>,
    /// The piece of wall round each of `graphics`, where the schedule shows one.
    pub walls: Vec<Option<WallPiece>>,
}

/// A graphic schedule's rows, with the elevation of each row's type and the wall round it.
#[derive(Default)]
struct GraphicRows {
    rows: Vec<Vec<Cell>>,
    graphics: Vec<Option<TypeGraphic>>,
    walls: Vec<Option<WallPiece>>,
}

/// A table as it reads now: each source worked out from the model, then each formula over the
/// columns' totals. Nothing is stored back: a drawing always reads the model as it is.
pub fn shown(m: &Model, t: &Table) -> Shown {
    let graphic_schedule = t.kind == TableKind::GraphicSchedule;
    let GraphicRows { rows: source_rows, graphics, walls } = match t.kind {
        TableKind::GraphicSchedule => graphic_schedule_data(m, t),
        TableKind::Legend if t.rows.is_empty() => {
            GraphicRows { rows: legend_rows(m, &t.category, &t.types, &t.columns), ..GraphicRows::default() }
        }
        _ => GraphicRows { rows: t.rows.clone(), ..GraphicRows::default() },
    };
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
    } else if graphic_schedule {
        (0..columns)
            .map(|i| match (i, t.columns.get(i)) {
                (0, Some(c)) if !c.heading.trim().is_empty() => c.heading.clone(),
                (0, _) => m.language.word(msg!("Graphic")).to_string(),
                (_, Some(c)) => {
                    if !c.label.trim().is_empty() {
                        c.label.clone()
                    } else {
                        graphic_schedule_column(&c.heading, m.language)
                            .map_or_else(|| c.heading.clone(), |key| graphic_schedule_heading(m, key))
                    }
                }
                _ => String::new(),
            })
            .collect()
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
    if graphic_schedule && let Some(first) = widths.first_mut() {
        let asked = t.columns.first().map_or(0.0, |c| c.width);
        *first = if asked > 0.0 { asked } else { GRAPHIC_WIDTH };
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
    Shown { headings, rows, widths, title_height, legend: t.kind == TableKind::Legend, graphic_schedule, graphics, walls }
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
        let sum: f64 = t.rows.iter().filter_map(|r| r.get(i)).filter_map(Value::as_f64).sum();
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

/// A door or window type a graphic schedule may show: a family type or one of the project's own, with its sizes and
/// operation worked out from the model.
#[derive(Clone, Debug, PartialEq)]
pub struct OpeningTypeEntry {
    /// Its name in the legend's `types` and row list: the type name, or `Family: Type` when names repeat.
    pub label: String,
    /// `door` or `window`.
    pub category: String,
    pub family: Option<String>,
    pub type_name: String,
    pub width: f64,
    pub height: f64,
    pub sill: f64,
    pub operation: Option<crate::model::Operation>,
}

impl OpeningTypeEntry {
    /// As a graphic schedule holds it.
    pub fn named(self) -> OpeningRef {
        OpeningRef { family: self.family, type_name: self.type_name }
    }

    /// Whether `want` is it, by its label or as `Family: Type` whether or not another type has its name.
    fn is(&self, want: &str) -> bool {
        self.label == want
            || self
                .family
                .as_ref()
                .is_some_and(|f| want.strip_prefix(f.as_str()).and_then(|t| t.strip_prefix(": ")) == Some(&self.type_name))
    }
}

/// Every door or window type in the model: the project's own types and the types of families of the category, in
/// model order, with `Family: Type` for names that repeat.
pub fn opening_types(m: &Model, category: &str) -> Vec<OpeningTypeEntry> {
    let cat = crate::commands::category(category);
    if !matches!(cat.as_str(), "door" | "window") {
        return Vec::new();
    }
    type RawOpening = (Option<String>, String, f64, f64, f64, Option<crate::model::Operation>);
    let mut raw: Vec<RawOpening> = Vec::new();
    let own = if cat == "door" { &m.types.door } else { &m.types.window };
    for (name, t) in own {
        raw.push((None, name.clone(), t.width, t.height, t.sill, t.operation));
    }
    let kind = if cat == "door" { crate::family::Category::Door } else { crate::family::Category::Window };
    for (fname, fam) in &m.families {
        if fam.category != kind {
            continue;
        }
        for type_name in fam.types.keys() {
            let values = fam.values_in(type_name, &BTreeMap::new(), crate::family::DEFAULT_WALL).ok();
            let num = |key: &str| match values.as_ref().and_then(|v| v.get(key)) {
                Some(crate::family::Val::Number(x)) => Some(*x),
                _ => None,
            };
            let width = num(crate::family::WIDTH).unwrap_or(0.0);
            let height = num(crate::family::HEIGHT).unwrap_or(0.0);
            let default_sill = if cat == "door" { 0.0 } else { 900.0 };
            let sill = num(crate::family::SILL).unwrap_or(default_sill);
            raw.push((Some(fname.clone()), type_name.clone(), width, height, sill, fam.operation));
        }
    }
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for (_, name, ..) in &raw {
        *counts.entry(name.clone()).or_insert(0) += 1;
    }
    raw.into_iter()
        .map(|(family, name, width, height, sill, operation)| {
            let repeated = counts.get(&name).copied().unwrap_or(0) > 1;
            let label = match (&family, repeated) {
                (Some(f), true) => format!("{f}: {name}"),
                _ => name.clone(),
            };
            OpeningTypeEntry { label, category: cat.clone(), family, type_name: name, width, height, sill, operation }
        })
        .collect()
}

/// The door or window types `wanted` names for a graphic schedule: none gives every type; each name is a label or an
/// unambiguous type name; an unknown or ambiguous name is an error listing the types there are.
pub fn select_opening_types(m: &Model, category: &str, wanted: &[String]) -> Result<Vec<OpeningTypeEntry>, String> {
    let all = opening_types(m, category);
    if wanted.is_empty() {
        return Ok(all);
    }
    let mut out: Vec<OpeningTypeEntry> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for want in wanted {
        let want = want.trim();
        if want.is_empty() {
            continue;
        }
        let entry: OpeningTypeEntry = if let Some(found) = all.iter().find(|e| e.is(want)) {
            found.clone()
        } else {
            let named: Vec<&OpeningTypeEntry> = all.iter().filter(|e| e.type_name == want).collect();
            match named.as_slice() {
                [one] => (*one).clone(),
                [] => {
                    let labels: Vec<&str> = all.iter().map(|e| e.label.as_str()).collect();
                    return Err(format!("there's no {category} type `{want}` (there are: {})", labels.join(", ")));
                }
                many => {
                    let labels: Vec<&str> = many.iter().map(|e| e.label.as_str()).collect();
                    return Err(format!("`{want}` names more than one {category} type: {}", labels.join(", ")));
                }
            }
        };
        if seen.insert(entry.label.clone()) {
            out.push(entry);
        }
    }
    Ok(out)
}

/// The type a new Graphic Legend chooses: the category's default family type when it has one (the starter `Single Door`
/// or `Fixed Window`, whose front elevation draws its forms and details), else the first family type, else the first type.
pub fn default_graphic_legend_type(m: &Model, category: &str) -> Option<String> {
    let cat = crate::commands::category(category);
    let all = opening_types(m, &cat);
    if let Some((f, t)) = m.default_family(&cat)
        && let Some(e) = all.iter().find(|e| e.family.as_deref() == Some(f) && e.type_name == t)
    {
        return Some(e.label.clone());
    }
    all.iter().find(|e| e.family.is_some()).or_else(|| all.first()).map(|e| e.label.clone())
}

/// One door or window type by category, family and type name, for a graphic legend and its checks.
pub fn opening_type_entry(m: &Model, category: &str, family: Option<&str>, type_name: &str) -> Option<OpeningTypeEntry> {
    let cat = crate::commands::category(category);
    if !matches!(cat.as_str(), "door" | "window") {
        return None;
    }
    let kind = if cat == "door" { crate::family::Category::Door } else { crate::family::Category::Window };
    if let Some(fname) = family {
        let f = m.families.get(fname)?;
        if f.category != kind || !f.types.contains_key(type_name) {
            return None;
        }
        let values = f.values_in(type_name, &BTreeMap::new(), crate::family::DEFAULT_WALL).ok()?;
        let num = |key: &str| match values.get(key) {
            Some(crate::family::Val::Number(x)) => Some(*x),
            _ => None,
        };
        let width = num(crate::family::WIDTH)?;
        let height = num(crate::family::HEIGHT)?;
        let sill = num(crate::family::SILL).unwrap_or(if cat == "door" { 0.0 } else { 900.0 });
        Some(OpeningTypeEntry {
            label: type_name.to_string(),
            category: cat,
            family: Some(fname.to_string()),
            type_name: type_name.to_string(),
            width,
            height,
            sill,
            operation: f.operation,
        })
    } else {
        let t = if cat == "door" { m.types.door.get(type_name)? } else { m.types.window.get(type_name)? };
        Some(OpeningTypeEntry {
            label: type_name.to_string(),
            category: cat,
            family: None,
            type_name: type_name.to_string(),
            width: t.width,
            height: t.height,
            sill: t.sill,
            operation: t.operation,
        })
    }
}

/// The front elevation of graphic legend `g`'s single type, or none where the type has none.
pub fn graphic_legend_graphic(m: &Model, g: &GraphicLegend) -> Option<TypeGraphic> {
    let entry = opening_type_entry(m, &g.category, g.family.as_deref(), &g.type_name)?;
    type_graphic(m, &entry.category, entry.family.as_deref(), &entry.type_name, entry.width, entry.height)
}

/// The box of graphic legend `g`'s elevation in its drafting view's coordinates: `[lo, hi]`.
pub fn graphic_legend_bounds(m: &Model, g: &GraphicLegend) -> Option<[P2; 2]> {
    let graphic = graphic_legend_graphic(m, g)?;
    let [xmin, zmin, xmax, zmax] = graphic.bounds;
    Some([P2(g.at.0 + xmin, g.at.1 + zmin), P2(g.at.0 + xmax, g.at.1 + zmax)])
}

/// What is wrong with graphic legend `g`, said of `graphic legend`.
pub fn check_graphic_legend(m: &Model, g: &GraphicLegend) -> Result<(), String> {
    let cat = crate::commands::category(&g.category);
    if !matches!(cat.as_str(), "door" | "window") {
        let what = if g.category.trim().is_empty() {
            "needs a category".to_string()
        } else {
            format!("shows one door or one window, not `{}`", g.category)
        };
        return Err(format!("graphic legend: {what}"));
    }
    if !matches!(m.elements.id(g.view).and_then(|id| m.elements.get(id)), Some(Element::DraftingView(_))) {
        return Err("graphic legend: a graphic legend goes in a drafting view".to_string());
    }
    if opening_type_entry(m, &cat, g.family.as_deref(), &g.type_name).is_none() {
        let family = g.family.as_deref().map_or_else(String::new, |f| format!(" of family `{f}`"));
        return Err(format!("graphic legend: there's no {cat} type `{}`{family}", g.type_name));
    }
    if g.title.chars().count() > MAX_TEXT {
        return Err(format!("graphic legend: its title is longer than {MAX_TEXT} characters"));
    }
    if g.title_font.chars().count() > MAX_TEXT {
        return Err(format!("graphic legend: its title font is longer than {MAX_TEXT} characters"));
    }
    Ok(())
}

/// A token name as a title's `{...}` matches it: case-insensitive, without spaces or underscores.
fn graphic_legend_token_key(name: &str) -> String {
    name.chars().filter(|c| !c.is_whitespace() && *c != '_').flat_map(char::to_lowercase).collect()
}

fn graphic_value_number(x: f64) -> String {
    let s = format!("{x:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-0" { "0".to_string() } else { s.to_string() }
}

fn graphic_family_value(m: &Model, kind: Option<crate::family::Kind>, value: &crate::family::Val) -> String {
    use crate::family::{Kind, Val};
    match (kind, value) {
        (_, Val::Text(text)) => text.clone(),
        (Some(Kind::YesNo), Val::Number(x)) => m.language.word(if *x != 0.0 { msg!("Yes") } else { msg!("No") }).to_string(),
        (Some(Kind::Integer), Val::Number(x)) => format!("{}", x.round()),
        (Some(Kind::Angle), Val::Number(x)) => format!("{}°", graphic_value_number(*x)),
        (Some(Kind::Area), Val::Number(x)) => {
            let (v, unit) = m.units.area(*x);
            format!("{} {unit}", graphic_value_number(v))
        }
        (Some(Kind::Volume), Val::Number(x)) => {
            let (v, unit) = m.units.volume(*x);
            format!("{} {unit}", graphic_value_number(v))
        }
        (Some(Kind::Power), Val::Number(x)) => {
            let (v, unit) = m.units.power(*x);
            format!("{} {unit}", graphic_value_number(v))
        }
        (Some(Kind::Airflow), Val::Number(x)) => {
            let (v, unit) = m.units.airflow(*x);
            format!("{} {unit}", graphic_value_number(v))
        }
        (Some(Kind::Length), Val::Number(x)) => m.units.length_to(*x, m.decimals),
        (_, Val::Number(x)) => graphic_value_number(*x),
        (_, Val::Currency(x)) => x.to_string(),
        (_, Val::Empty) => String::new(),
        (_, v @ Val::Choice { .. }) => v.chosen().map_or_else(String::new, |(family, ty)| format!("{family}: {ty}")),
    }
}

/// The parameters a Graphic Legend's title may insert in braces: `(name, value)` in the project's units, the family and
/// type names, the opening's dimensions and operation, and its family's parameters.
pub fn graphic_legend_parameter_tokens(m: &Model, g: &GraphicLegend) -> Vec<(String, String)> {
    let Some(entry) = opening_type_entry(m, &g.category, g.family.as_deref(), &g.type_name) else { return Vec::new() };
    let mut out: Vec<(String, String)> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut push = |name: &str, value: String| {
        if seen.insert(graphic_legend_token_key(name)) {
            out.push((name.to_string(), value));
        }
    };
    push("FamilyName", entry.family.clone().unwrap_or_default());
    push("FamilyType", entry.type_name.clone());
    let category = if entry.category == "window" { msg!("Window") } else { msg!("Door") };
    push("Category", m.language.word(category).to_string());
    push("Width", m.units.length_to(entry.width, m.decimals));
    push("Height", m.units.length_to(entry.height, m.decimals));
    push("Sill", m.units.length_to(entry.sill, m.decimals));
    push("Operation", entry.operation.map_or_else(String::new, |op| m.language.word(op.label()).to_string()));
    if let Some(family_name) = &entry.family
        && let Some(family) = m.families.get(family_name)
        && let Ok(values) = family.values_in(&entry.type_name, &BTreeMap::new(), crate::family::DEFAULT_WALL)
    {
        for p in &family.parameters {
            if let Some(value) = values.get(&p.name) {
                push(&p.name, graphic_family_value(m, Some(p.kind), value));
            }
        }
        for (name, value) in &values {
            let kind = family.parameters.iter().find(|p| &p.name == name).map(|p| p.kind);
            push(name, graphic_family_value(m, kind, value));
        }
    }
    out
}

/// Graphic legend `g`'s title with `{parameter}` tokens replaced by [`graphic_legend_parameter_tokens`]' values;
/// unknown tokens stay as they are.
pub fn graphic_legend_title(m: &Model, g: &GraphicLegend) -> String {
    let values: BTreeMap<String, String> =
        graphic_legend_parameter_tokens(m, g).into_iter().map(|(name, value)| (graphic_legend_token_key(&name), value)).collect();
    let text = g.title.as_str();
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('}') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let inner = &after[..end];
        if let Some(value) = values.get(&graphic_legend_token_key(inner)) {
            out.push_str(value);
        } else {
            out.push_str(&rest[start..start + 1 + end + 1]);
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

/// Draw graphic legend `g` in `d`: its type's front elevation at actual size in the drafting view's millimetres,
/// and its title lettered below it.
pub fn draw_graphic_legend(d: &mut Drawing, m: &Model, g: &GraphicLegend) {
    let Some(graphic) = graphic_legend_graphic(m, g) else { return };
    for line in &graphic.lines {
        if line.len() < 2 {
            continue;
        }
        let pts: Vec<(f32, f32)> = line.iter().map(|p| d.view.px(P2(g.at.0 + p.0, g.at.1 + p.1))).collect();
        d.stroke(pts, Pen::MEDIUM, INK, None, false);
    }
    let title = graphic_legend_title(m, g);
    if !title.trim().is_empty() {
        let view_id = m.elements.id(g.view);
        let n = view_id.map_or(1.0, |id| crate::graphics::scale_of(m, id));
        let cx = g.at.0 + (graphic.bounds[0] + graphic.bounds[2]) / 2.0;
        let cy = g.at.1 + graphic.bounds[1] - 1.6 * 2.5 * n;
        let (px, py) = d.view.px(P2(cx, cy));
        let font = if g.title_font.trim().is_empty() { crate::text::LETTERING.to_string() } else { g.title_font.clone() };
        let tt = crate::text::TextType { font, size: 2.5, ..Default::default() };
        let layout = crate::text::layout(&tt, &title, &crate::text::styles(&tt, &title, false, &[]));
        let k = d.px(sheet::DENSITY as f32);
        let at = (px - layout.width as f32 * k / 2.0, py - layout.height as f32 * k / 2.0);
        crate::render::lettering(d, &layout, crate::render::NoteFrame { at, k, angle: 0.0 }, INK);
    }
}

/// A graphic schedule's heading for a canonical column key, in the project's language.
#[allow(clippy::needless_match)]
fn graphic_schedule_heading(m: &Model, key: &str) -> String {
    let english = match key {
        "Type" => msg!("Type"),
        "Family" => msg!("Family"),
        "Width" => msg!("Width"),
        "Height" => msg!("Height"),
        "Sill" => msg!("Sill"),
        "Operation" => msg!("Operation"),
        other => other,
    };
    m.language.word(english).to_string()
}

/// A graphic schedule's rows and the elevation of each row's type, read from the model.
fn graphic_schedule_data(m: &Model, t: &Table) -> GraphicRows {
    let category = crate::commands::category(&t.category);
    if !matches!(category.as_str(), "door" | "window") || t.columns.is_empty() {
        return GraphicRows::default();
    }
    let entries = select_opening_types(m, &category, &t.types).unwrap_or_default();
    let mut rows = Vec::with_capacity(entries.len());
    let mut graphics = Vec::with_capacity(entries.len());
    let mut walls = Vec::with_capacity(entries.len());
    for e in &entries {
        let mut row = Vec::with_capacity(t.columns.len());
        row.push(Cell::literal(""));
        for c in t.columns.iter().skip(1) {
            let text = match graphic_schedule_column(&c.heading, m.language) {
                Some("Type") => e.type_name.clone(),
                Some("Family") => e.family.clone().unwrap_or_default(),
                Some("Width") => m.units.length_to(e.width, m.decimals),
                Some("Height") => m.units.length_to(e.height, m.decimals),
                Some("Sill") => m.units.length_to(e.sill, m.decimals),
                Some("Operation") => e.operation.map(|op| m.language.word(op.label()).to_string()).unwrap_or_default(),
                _ => String::new(),
            };
            row.push(Cell::literal(text));
        }
        rows.push(row);
        if t.wall_around > 0.0 {
            let mut faces = Vec::new();
            let mut graphic = elevation(m, &category, e.family.as_deref(), &e.type_name, (e.width, e.height), Some(&mut faces));
            let wall = wall_piece(m, e, t.wall_around, faces);
            // The drawing is fitted with its wall, so the opening keeps its proportions to it.
            if let (Some(g), Some(w)) = (&mut graphic, &wall) {
                let (a, b) = (g.bounds, w.bounds);
                g.bounds = [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])];
            }
            graphics.push(graphic);
            walls.push(wall);
        } else {
            graphics.push(type_graphic(m, &category, e.family.as_deref(), &e.type_name, e.width, e.height));
            walls.push(None);
        }
    }
    GraphicRows { rows, graphics, walls }
}

/// The rows of a graphic schedule, read from the model.
pub fn graphic_schedule_rows(m: &Model, t: &Table) -> Vec<Vec<Cell>> {
    graphic_schedule_data(m, t).rows
}

/// What graphic schedule `g` says, as a schedule's table: its rows without their elevations, for a file of text and numbers.
pub(crate) fn graphic_schedule_text(m: &Model, g: &GraphicSchedule) -> schedule::Table {
    let sh = shown(m, &g.table(m));
    let columns =
        sh.headings.iter().skip(1).map(|h| schedule::Column { field: h.clone(), heading: h.clone(), ..Default::default() }).collect();
    let rows: Vec<Vec<serde_json::Value>> =
        sh.rows.into_iter().map(|r| r.into_iter().skip(1).map(serde_json::Value::String).collect()).collect();
    schedule::Table { columns, ids: vec![Vec::new(); rows.len()], rows, totals: None, bands: Vec::new(), groups: Vec::new() }
}

/// The front elevation of a door or window type, or none when its sizes are degenerate. A family's elevation comes
/// from its forms in the front view at medium detail; a project-owned type is its clear opening's rectangle.
pub fn type_graphic(m: &Model, category: &str, family: Option<&str>, type_name: &str, width: f64, height: f64) -> Option<TypeGraphic> {
    elevation(m, category, family, type_name, (width, height), None)
}

/// [`type_graphic`], also collecting into `faces` the family's triangles as the elevation sees them, none for a type drawn
/// as its clear opening.
fn elevation(
    m: &Model,
    category: &str,
    family: Option<&str>,
    type_name: &str,
    (width, height): (f64, f64),
    mut faces: Option<&mut Vec<Vec<P2>>>,
) -> Option<TypeGraphic> {
    if let Some(fname) = family
        && let Some(f) = m.families.get(fname)
    {
        let kind =
            if crate::commands::category(category) == "door" { crate::family::Category::Door } else { crate::family::Category::Window };
        if f.category == kind
            && let Some(g) = family_elevation(f, type_name, width, height, faces.as_deref_mut())
        {
            return Some(g);
        }
    }
    if let Some(faces) = faces {
        faces.clear();
    }
    opening_rectangle(width, height)
}

/// The piece of wall round type `e`: `around` mm of it on each side of the opening (a door's stops at the floor), the opening
/// the type cuts in a wall, and those of the elevation's `faces` that hide some of the wall. None for a degenerate opening.
fn wall_piece(m: &Model, e: &OpeningTypeEntry, around: f64, faces: Vec<Vec<P2>>) -> Option<WallPiece> {
    let clear = opening_rectangle(e.width, e.height)?;
    let voids = e.family.as_ref().and_then(|name| m.families.get(name)).map(|f| void_outlines(f, &e.type_name)).unwrap_or_default();
    let whole = voids.is_empty();
    // `lines` is closed on its first point, which a ring leaves out.
    let holes: Vec<Vec<P2>> = if whole {
        clear.lines.iter().map(|l| l.iter().take(4).copied().collect()).collect()
    } else {
        voids.into_iter().map(ccw).collect()
    };
    let mut bounds = holes.iter().flatten().fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |b, p| {
        [b[0].min(p.0), b[1].min(p.1), b[2].max(p.0), b[3].max(p.1)]
    });
    let floor = e.category == "door";
    bounds[0] -= around;
    bounds[2] += around;
    bounds[3] += around;
    bounds[1] = if floor { 0.0 } else { bounds[1] - around };
    // A void that starts under the floor cuts no wall there, and leaves no outline below it.
    let holes = if floor { holes.iter().map(|h| crate::geom::clip(h, |p| p.1)).filter(|h| h.len() >= 3).collect() } else { holes };
    let [xmin, zmin, xmax, zmax] = clear.bounds;
    let inside = |p: &P2| p.0 >= xmin && p.0 <= xmax && p.1 >= zmin && p.1 <= zmax;
    let covers = faces.into_iter().filter(|f| crate::geom::area(f).abs() > 1e-3 && !(whole && f.iter().all(inside))).map(ccw).collect();
    Some(WallPiece { bounds, holes, covers, floor })
}

/// The outlines the family's host-cutting voids leave in the middle of its wall, x along the wall and z up; none for a family
/// without them, or that doesn't build, whose opening is its width by its height.
fn void_outlines(f: &crate::family::Family, type_name: &str) -> Vec<Vec<P2>> {
    let Ok(voids) = f.values_in(type_name, &BTreeMap::new(), crate::family::DEFAULT_WALL).and_then(|v| f.host_voids(&v)) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for tris in &voids {
        let along = tris.iter().flatten().map(|p| p[0]);
        let (lo, hi) = (along.clone().fold(f64::INFINITY, f64::min) - 1.0, along.fold(f64::NEG_INFINITY, f64::max) + 1.0);
        if !(lo.is_finite() && hi.is_finite()) {
            continue;
        }
        let rings = crate::view3d::slice(tris, P2(lo, 0.0), P2(1.0, 0.0), hi - lo).unwrap_or_default();
        out.extend(rings.into_iter().map(|r| r.into_iter().map(|p| P2(p.0 + lo, p.1)).collect::<Vec<P2>>()).filter(|r| r.len() >= 3));
    }
    out
}

/// `ring` turned counter-clockwise, so rings filled together add up where they overlap.
fn ccw(mut ring: Vec<P2>) -> Vec<P2> {
    if crate::geom::area(&ring) < 0.0 {
        ring.reverse();
    }
    ring
}

/// The clear opening as a rectangle, `Width × Height`, centred on x = 0 with its bottom at z = 0.
pub fn opening_rectangle(width: f64, height: f64) -> Option<TypeGraphic> {
    if !(width.is_finite() && height.is_finite() && width > 1e-6 && height > 1e-6) {
        return None;
    }
    let (half, top) = (width / 2.0, height);
    Some(TypeGraphic {
        bounds: [-half, 0.0, half, top],
        lines: vec![vec![P2(-half, 0.0), P2(half, 0.0), P2(half, top), P2(-half, top), P2(-half, 0.0)]],
    })
}

/// A family type's front elevation, projected to x–z from the forms `Family::pieces` builds: silhouette and crease
/// edges (faces meeting above 20 degrees) of the forms visible in Front/Back at Medium detail, no triangulation
/// diagonals. None where there is nothing to draw, so the caller falls back to the clear opening.
fn family_elevation(
    f: &crate::family::Family,
    type_name: &str,
    width: f64,
    height: f64,
    mut faces: Option<&mut Vec<Vec<P2>>>,
) -> Option<TypeGraphic> {
    let values = f.values_in(type_name, &BTreeMap::new(), crate::family::DEFAULT_WALL).ok()?;
    let pieces = f.pieces(&values).ok()?;
    // An edge is known by its ends in the family's three axes: seen from the front, a front face's edge and a back face's
    // may fall on each other, and the diagonals across the two would read as a crease between them. So would those of two
    // solids standing back to back (a sash's inside and outside halves), so each solid's edges are its own.
    type Corner = [i64; 3];
    let mut lines: Vec<Vec<P2>> = Vec::new();
    let mut drawn: BTreeSet<((i64, i64), (i64, i64))> = BTreeSet::new();
    let micron = |v: f64| (v * 1000.0).round() as i64;
    let quant = |p: P2| (micron(p.0), micron(p.1));
    for piece in &pieces {
        if let Some(vis) = piece.vis
            && !vis.along(crate::family::visibility::Class::FrontBack, crate::graphics::Detail::Medium, false)
        {
            continue;
        }
        let mut edges: BTreeMap<(Corner, Corner), EdgeFaces> = BTreeMap::new();
        for tri in &piece.tris {
            let normal = tri_normal(*tri);
            let projected = [P2(tri[0][0], tri[0][2]), P2(tri[1][0], tri[1][2]), P2(tri[2][0], tri[2][2])];
            if let Some(faces) = faces.as_deref_mut() {
                faces.push(projected.to_vec());
            }
            for k in 0..3 {
                let (a, b) = (projected[k], projected[(k + 1) % 3]);
                if quant(a) == quant(b) {
                    continue;
                }
                let (ka, kb) = (tri[k].map(micron), tri[(k + 1) % 3].map(micron));
                let key = if ka < kb { (ka, kb) } else { (kb, ka) };
                let entry = edges.entry(key).or_default();
                if entry.normals.is_empty() {
                    entry.points = if ka < kb { (a, b) } else { (b, a) };
                }
                entry.normals.push(normal);
            }
        }
        for edge in edges.values() {
            let keep = match edge.normals.as_slice() {
                [] => false,
                [_] => true,
                [first, others @ ..] => others.iter().any(|other| {
                    let dot = first[0] * other[0] + first[1] * other[1] + first[2] * other[2];
                    dot.clamp(-1.0, 1.0).acos().to_degrees() > 20.0
                }),
            };
            if !keep {
                continue;
            }
            let (a, b) = edge.points;
            let (ka, kb) = (quant(a), quant(b));
            if drawn.insert(if ka < kb { (ka, kb) } else { (kb, ka) }) {
                lines.push(vec![a, b]);
            }
            if lines.len() > MAX_GRAPHIC_SEGMENTS {
                return None;
            }
        }
    }
    if lines.is_empty() {
        return None;
    }
    let mut xmin = f64::INFINITY;
    let mut zmin = f64::INFINITY;
    let mut xmax = f64::NEG_INFINITY;
    let mut zmax = f64::NEG_INFINITY;
    for p in lines.iter().flatten() {
        if !(p.0.is_finite() && p.1.is_finite()) {
            return None;
        }
        xmin = xmin.min(p.0);
        zmin = zmin.min(p.1);
        xmax = xmax.max(p.0);
        zmax = zmax.max(p.1);
    }
    if !(xmax - xmin > 1e-6 && zmax - zmin > 1e-6) {
        // A line-like projection still has a readable box from the width and height; fall back to the opening.
        let _ = (width, height);
        return None;
    }
    Some(TypeGraphic { bounds: [xmin, zmin, xmax, zmax], lines })
}

#[derive(Default)]
struct EdgeFaces {
    /// The first triangle's endpoints, in the order of the edge's canonical key.
    points: (P2, P2),
    /// The normals of the triangles that share it.
    normals: Vec<[f64; 3]>,
}

/// A triangle's unit normal, or zero for a degenerate triangle.
fn tri_normal(tri: [[f64; 3]; 3]) -> [f64; 3] {
    let a = [tri[1][0] - tri[0][0], tri[1][1] - tri[0][1], tri[1][2] - tri[0][2]];
    let b = [tri[2][0] - tri[0][0], tri[2][1] - tri[0][1], tri[2][2] - tri[0][2]];
    let cross = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let len = (cross[0] * cross[0] + cross[1] * cross[1] + cross[2] * cross[2]).sqrt();
    if len > 1e-12 { [cross[0] / len, cross[1] / len, cross[2] / len] } else { [0.0; 3] }
}

/// Where [`fit_graphic`] puts a point of the elevation boxed by `bounds` in a `w × h` cell with `pad` on every side; none
/// when there is nothing to fit.
fn fitting([xmin, zmin, xmax, zmax]: [f64; 4], w: f64, h: f64, pad: f64) -> Option<impl Fn(P2) -> P2> {
    if !(w.is_finite() && h.is_finite() && pad.is_finite()) || w <= 2.0 * pad || h <= 2.0 * pad {
        return None;
    }
    let (bw, bh) = (xmax - xmin, zmax - zmin);
    if !(bw.is_finite() && bh.is_finite() && bw > 1e-6 && bh > 1e-6) {
        return None;
    }
    let s = ((w - 2.0 * pad) / bw).min((h - 2.0 * pad) / bh);
    if !(s.is_finite() && s > 0.0) {
        return None;
    }
    let (cx, cy, mx, mz) = (w / 2.0, h / 2.0, (xmin + xmax) / 2.0, (zmin + zmax) / 2.0);
    Some(move |p: P2| P2(cx + (p.0 - mx) * s, cy - (p.1 - mz) * s))
}

/// Fit `g` into a `w × h` box (units of the canvas, y down) with `pad` on every side, centred and keeping its
/// proportions. Returns polylines in the box's coordinates, from its top left corner; empty when there is nothing to fit.
pub fn fit_graphic(g: &TypeGraphic, w: f64, h: f64, pad: f64) -> Vec<Vec<P2>> {
    let Some(at) = fitting(g.bounds, w, h, pad) else { return Vec::new() };
    g.lines.iter().filter(|l| l.len() >= 2).map(|line| line.iter().map(|p| at(*p)).collect()).collect()
}

/// Draw the piece of wall `w` through `at`, which places its millimetres in the drawing: its tone with a thin edge, then the
/// opening and what of the family hides the wall in the paper's white, for the elevation's lines to go over. `at` keeps
/// rings' turn, so those that overlap add up in one fill.
fn draw_wall(d: &mut Drawing, w: &WallPiece, at: impl Fn(P2) -> (f32, f32)) {
    // Filled as a picture is: by the non-zero rule, and keeping its colours while the schedule is selected, whose tint over
    // both fills alike would lose the opening in its wall.
    let fill = |d: &mut Drawing, rings, color| {
        let part = std::mem::replace(&mut d.part, Part::Picture);
        d.push(Prim::Fill { rings, color });
        d.part = part;
    };
    let ring = |r: &Vec<P2>| r.iter().map(|p| at(*p)).collect::<Vec<_>>();
    let [xmin, zmin, xmax, zmax] = w.bounds;
    let edge = vec![P2(xmin, zmin), P2(xmin, zmax), P2(xmax, zmax), P2(xmax, zmin)];
    fill(d, vec![ring(&edge)], WALL_TONE);
    // A window's wall is edged all round; its last side is given like the others, since a hairline the painter closes by
    // itself comes out a pixel off level.
    let round = if w.floor { ring(&edge) } else { edge.iter().chain(edge.first()).map(|p| at(*p)).collect() };
    d.stroke(round, Pen::HAIRLINE, INK, None, false);
    // The opening's edge is inked under the white, which leaves its outer half: a fine line round all its outlines
    // together, with none where two of them meet.
    for hole in &w.holes {
        d.stroke(ring(hole), Pen::MEDIUM, INK, None, true);
    }
    fill(d, w.holes.iter().chain(&w.covers).map(ring).collect(), crate::render::PAPER);
    if w.floor {
        d.stroke(vec![at(P2(xmin, 0.0)), at(P2(xmax, 0.0))], Pen::HEAVY, INK, None, false);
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
        TableKind::GraphicSchedule => {
            t.graphic = Some(Graphic::Elevation);
            t.rows = graphic_schedule_rows(m, t);
        }
        TableKind::Notes => {
            t.rows = t.items.iter().enumerate().map(|(i, item)| vec![Cell::literal(format!("{}. {item}", i + 1))]).collect()
        }
        TableKind::Table => {}
    }
    check(m, t)
}

/// What is wrong with the sizes of table `t`, its style and its columns, said of `who`: what every kind of table keeps to.
fn check_shape(t: &Table, who: &str) -> Result<(), String> {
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
    Ok(())
}

/// What is wrong with a table, said of `who`.
pub fn check(m: &Model, t: &Table) -> Result<(), String> {
    let who = t.kind.name();
    check_shape(t, who)?;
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
        if mrg.row >= t.rows.len() || mrg.col >= t.columns.len() || mrg.span == 0 || mrg.col.saturating_add(mrg.span) > t.columns.len() {
            return Err(format!("{who}: merge at row {}, column {} doesn't fit the table", mrg.row + 1, mrg.col + 1));
        }
    }
    if t.wall_around != 0.0 && t.kind != TableKind::GraphicSchedule {
        return Err(format!("{who}: `wall_around` is for a graphic schedule only"));
    }
    match t.kind {
        TableKind::Legend => {
            if t.graphic.is_some() {
                return Err(format!("{who}: `graphic` is for a graphic schedule only"));
            }
            if t.category.trim().is_empty() {
                return Err(format!("{who}: a legend needs a category"));
            }
            // A legend of analysis colours lists a view's bands, not a category's types.
            if !of_view(t) && m.type_names(&t.category).is_empty() {
                return Err(format!("{who}: there are no types of `{}` to show", t.category));
            }
        }
        TableKind::GraphicSchedule => check_graphic_schedule_table(m, t, who, true)?,
        TableKind::Table | TableKind::Notes => {
            if t.graphic.is_some() {
                return Err(format!("{who}: `graphic` is for a graphic schedule only"));
            }
        }
    }
    if t.kind == TableKind::Notes && t.items.is_empty() && t.rows.is_empty() {
        return Err(format!("{who}: a note block needs items"));
    }
    if t.kind != TableKind::Notes && t.kind != TableKind::GraphicSchedule && (t.columns.is_empty() || t.rows.is_empty()) {
        return Err(format!("{who}: a table needs at least one column and one row"));
    }
    Ok(())
}

/// What is wrong with graphic schedule `g`, said of `graphic schedule`.
pub fn check_graphic_schedule(m: &Model, g: &GraphicSchedule) -> Result<(), String> {
    let who = "graphic schedule";
    let t = g.table(m);
    check_shape(&t, who)?;
    if let Some(merge) = t.merges.iter().find(|x| x.span == 0 || x.row >= MAX_ROWS || x.col.saturating_add(x.span) > t.columns.len()) {
        return Err(format!("{who}: merge at row {}, column {} doesn't fit the table", merge.row, merge.col));
    }
    // Each is there: a type it lists is held by its name, as an element's is.
    let there = opening_types(m, &g.category);
    if let Some(gone) = g.types.iter().find(|t| !there.iter().any(|e| e.family == t.family && e.type_name == t.type_name)) {
        let of = gone.family.as_ref().map_or_else(String::new, |f| format!(" of family `{f}`"));
        return Err(format!("{who}: there's no {} type `{}`{of}", g.category, gone.type_name));
    }
    check_graphic_schedule_table(m, &t, who, false)
}

fn check_graphic_schedule_table(m: &Model, t: &Table, who: &str, need_sheet: bool) -> Result<(), String> {
    if t.graphic != Some(Graphic::Elevation) {
        return Err(format!("{who}: a graphic schedule needs `graphic` of elevation"));
    }
    let cat = crate::commands::category(&t.category);
    if !matches!(cat.as_str(), "door" | "window") {
        let what = if t.category.trim().is_empty() {
            "needs a category".to_string()
        } else {
            format!("shows doors or windows, not `{}`", t.category)
        };
        return Err(format!("{who}: a graphic schedule {what}"));
    }
    if need_sheet {
        let host = m.elements.id(t.view).and_then(|id| m.elements.get(id));
        if !matches!(host, Some(Element::Sheet(_))) {
            return Err(format!("{who}: a graphic schedule goes on a sheet"));
        }
    }
    if t.columns.is_empty() {
        return Err(format!("{who}: a graphic schedule needs at least its graphic column"));
    }
    let first = &t.columns[0];
    if first.heading.chars().count() > MAX_TEXT {
        return Err(format!("{who}: column 1's heading is too long"));
    }
    for (i, c) in t.columns.iter().enumerate().skip(1) {
        if c.label.chars().count() > MAX_TEXT {
            return Err(format!("{who}: column {}'s heading is too long", i + 1));
        }
    }
    if !(0.0..=MAX_WALL_AROUND).contains(&t.wall_around) {
        return Err(format!("{who}: wall_around is 0 (no wall) to {MAX_WALL_AROUND} mm, not {}", t.wall_around));
    }
    if first.width != 0.0 && !(first.width.is_finite() && (MIN_GRAPHIC_WIDTH..=MAX_GRAPHIC_WIDTH).contains(&first.width)) {
        return Err(format!("{who}: graphic_width is 0 or {MIN_GRAPHIC_WIDTH} to {MAX_GRAPHIC_WIDTH} mm, not {}", first.width));
    }
    for (i, c) in t.columns.iter().enumerate().skip(1) {
        if graphic_schedule_column(&c.heading, m.language).is_none() {
            return Err(format!(
                "{who}: column {} (`{}`) isn't a graphic schedule column; there are: {}",
                i + 1,
                c.heading,
                GRAPHIC_SCHEDULE_COLUMNS.join(", ")
            ));
        }
    }
    if !t.items.is_empty() {
        return Err(format!("{who}: a graphic schedule has no items"));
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
        if t.kind == TableKind::GraphicSchedule && !(heading_rows == 1 && i == 0) {
            // A graphic schedule's rows are as tall as Row Height asks; 0 keeps them tall enough for an elevation.
            let height = if t.style.row_height > 0.0 { t.style.row_height } else { natural.max(GRAPHIC_HEIGHT) };
            heights.push(height.max(4.0));
            continue;
        }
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

/// Draw `t` in `d` at its own `at`: an annotation on a sheet or in a view.
pub fn draw(d: &mut Drawing, m: &Model, t: &Table) {
    let at = d.view.px(t.at);
    draw_at(d, m, t, at);
}

/// Draw `t` in `d` with its top left corner at `origin` (drawing pixels, paper millimetres at [`sheet::DENSITY`]): its
/// title, its heading, its rows, its rules, a legend's samples and a graphic schedule's elevations.
pub fn draw_at(d: &mut Drawing, m: &Model, t: &Table, (x, y): (f32, f32)) {
    let sh = shown(m, t);
    let heights = row_heights(t, &sh);
    let width: f64 = sh.widths.iter().sum();
    let total = sh.title_height + heights.iter().sum::<f64>();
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
            if sh.graphic_schedule && !*heading && c == 0 {
                // A graphic schedule's first column: the row's type elevation, fitted in its cell.
                if let Some(Some(g)) = sh.graphics.get(model_row) {
                    if let Some(Some(w)) = sh.walls.get(model_row)
                        && let Some(fit) = fitting(g.bounds, merged, *height, GRAPHIC_PAD)
                    {
                        draw_wall(d, w, |p| {
                            let p = fit(p);
                            point(left + p.0, top + p.1)
                        });
                    }
                    for line in fit_graphic(g, merged, *height, GRAPHIC_PAD) {
                        if line.len() < 2 {
                            continue;
                        }
                        let pts: Vec<(f32, f32)> = line.iter().map(|p| point(left + p.0, top + p.1)).collect();
                        d.stroke(pts, Pen::FINE, INK, None, false);
                    }
                }
            } else {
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
