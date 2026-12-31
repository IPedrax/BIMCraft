//! Schedules taken to a spreadsheet and back: [`schedule_export`] writes a workbook that knows which element each row is and
//! what each cell said, or a text file; [`schedule_import`] reads what was typed there, holds it to what the file said when it
//! was written and to what the project says now, and writes the difference by `schedule_edit`'s code (`super::cells`).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde_json::{Value, json};

use super::cells::{self, typed};
use super::groups::{self, Line};
use super::{Alignment, Column, Kind, Show, Table, cell_look, field_value_with, shown_formatted, table_kept};
use crate::commands::{bad, flag, only, string};
use crate::engine::Session;
use crate::ids::Guid;
use crate::language::Language;
use crate::model::{Id, Model, Schedule};
use crate::parameters::table::{bytes_of, decode, read_separated};
use crate::rooms::Rooms;
use crate::units::{AreaUnit, Quantity, Units, VolumeUnit};
use crate::xlsx::Cell;
use crate::xlsx::book::{self, Book, Choices, Put, Said, Style};

type R = Result<Value, String>;

/// The hidden sheet that says what the workbook was written from, and the one the drop-downs choose from.
const MEMORY: &str = "_BIMCraft";
const LISTS: &str = "_Lists";
/// What the hidden sheet's first cell says, and the layout of what follows.
const MARK: &str = "BIMCraft schedules";
const LAYOUT: f64 = 1.0;
/// The heading of the column that says which element a row is.
const KEY: &str = "GUID";
/// What that column says in the totals' row.
const TOTAL: &str = "total";
/// What it says in a group's heading.
const OPENS: &str = "heading";

/// Which of them band `b` of `t` is marked with.
fn marked(t: &Table, b: usize) -> &'static str {
    if t.bands.get(b).is_some_and(|b| b.footer) { TOTAL } else { OPENS }
}

/// The most schedules in one workbook, rows in all of them, and columns in one.
const MAX_SCHEDULES: usize = 64;
const MAX_ROWS: usize = 200_000;
const MAX_COLUMNS: usize = 200;
/// GUIDs on one line of the hidden sheet.
const GUIDS: usize = 200;
/// The most stretches of rows a column's drop-downs are given for, and the most lists.
const MAX_STRETCHES: usize = 500;
const MAX_LISTS: usize = 500;
/// The most rows looked through for a sheet's headings.
const HEADINGS_WITHIN: usize = 20;
/// The most rows named one by one as gone, or as new.
const MAX_NAMED: usize = 200;

const READ_ONLY: [u8; 3] = [242, 242, 242];
const READ_ONLY_INK: [u8; 3] = [110, 110, 110];
const HEADING: [u8; 3] = [221, 226, 232];

/// What one of the unit column `c` is in in a file is in the model's (mm, m², m³), and the unit's name; 1 and none for what has
/// no unit.
fn unit(m: &Model, c: &Column) -> (f64, &'static str) {
    let (units, display) = super::in_unit(m.units, &m.display, c.kind, c.format.as_ref());
    match c.kind {
        Kind::Length => length_unit(units),
        // How many of the unit are in a square metre, and in a cubic one.
        Kind::Area => match display.area(units, 1e6) {
            (n, name) if n > 0.0 => (1.0 / n, name),
            _ => (1.0, "m²"),
        },
        Kind::Volume => match display.volume(units, 1e9) {
            (n, name) if n > 0.0 => (1.0 / n, name),
            _ => (1.0, "m³"),
        },
        Kind::Power => (1.0 / m.units.power(1.0).0, m.units.power(0.0).1),
        Kind::Airflow => (1.0 / m.units.airflow(1.0).0, m.units.airflow(0.0).1),
        _ => (1.0, ""),
    }
}

/// Feet and inches are counted in feet: a spreadsheet adds up no `3'-6"`.
fn length_unit(u: Units) -> (f64, &'static str) {
    match u {
        Units::Millimetres => (1.0, "mm"),
        Units::Centimetres => (10.0, "cm"),
        Units::Metres => (1000.0, "m"),
        Units::Inches => (25.4, "in"),
        Units::Feet | Units::FeetInches => (304.8, "ft"),
    }
}

/// The unit a heading ends with, in parentheses, and what one of it is.
fn unit_said(kind: Kind, name: &str) -> Option<f64> {
    match kind {
        Kind::Length => Units::ALL.into_iter().map(length_unit).find(|(_, n)| *n == name).map(|(per, _)| per),
        Kind::Area => AreaUnit::from_symbol(name).map(|u| u.mm2_per() / 1e6),
        Kind::Volume => VolumeUnit::from_symbol(name).map(|u| u.mm3_per() / 1e9),
        Kind::Power => [Units::Metres, Units::Feet].map(|u| u.power(1.0)).into_iter().find(|(_, n)| *n == name).map(|(per, _)| 1.0 / per),
        Kind::Airflow => {
            [Units::Metres, Units::Feet].map(|u| u.airflow(1.0)).into_iter().find(|(_, n)| *n == name).map(|(per, _)| 1.0 / per)
        }
        _ => None,
    }
}

/// `x` without the last digits a division leaves.
fn tidy(x: f64) -> f64 {
    let r = (x * 1e9).round() / 1e9;
    if r.is_finite() { r } else { x }
}

/// A column's heading with its unit.
fn titled(m: &Model, c: &Column) -> String {
    match unit(m, c).1 {
        "" => c.full_heading(),
        u => format!("{} ({u})", c.full_heading()),
    }
}

/// A value as a cell of the file has it: a number in the column's unit, a yes or no in the project's language.
fn told(l: Language, per: f64, v: &Value) -> Cell {
    match v {
        Value::Null => Cell::Empty,
        Value::Bool(b) => Cell::Text(l.word(if *b { "Yes" } else { "No" }).to_string()),
        Value::Number(x) => x.as_f64().map_or(Cell::Empty, |x| Cell::Number(tidy(x / per))),
        Value::String(s) if s.is_empty() => Cell::Empty,
        v => Cell::Text(super::cell(v)),
    }
}

/// A column's number format: the decimals and the words its cells show in the project.
fn format_of(m: &Model, c: &Column, no_zero: bool) -> String {
    let own = c.format.clone().unwrap_or_default();
    let quantity = match c.kind {
        Kind::Text | Kind::YesNo | Kind::Image => return "@".into(),
        Kind::Length => Some(Quantity::Length),
        Kind::Area => Some(Quantity::Area),
        Kind::Volume => Some(Quantity::Volume),
        Kind::Number | Kind::Power | Kind::Airflow => None,
    };
    let decimals = own.decimals.or_else(|| {
        let q = quantity?;
        m.display.options(q).decimals.or_else(|| (q != Quantity::Length || m.units != Units::Millimetres).then(|| q.default_decimals()))
    });
    let number = match decimals {
        Some(n) => {
            let whole = if own.thousands.unwrap_or(false) { "#,##0" } else { "0" };
            if n == 0 { whole.to_string() } else { format!("{whole}.{}", "0".repeat(usize::from(n.min(10)))) }
        }
        None if own.thousands.unwrap_or(false) => "#,##0.######".into(),
        None => "General".into(),
    };
    let word =
        |w: &Option<String>| w.as_deref().filter(|w| !w.is_empty()).map(|w| format!("\"{}\"", w.replace('"', ""))).unwrap_or_default();
    let number = format!("{}{number}{}", word(&own.prefix), word(&own.suffix));
    match (number.as_str(), no_zero) {
        ("General", false) => String::new(),
        (n, true) => format!("{n};-{n};;@"),
        (n, false) => n.to_string(),
    }
}

/// The key of each row: its first element's GUID, and which of them where one element has several rows.
fn keys(m: &Model, t: &Table) -> Vec<String> {
    let mut seen: BTreeMap<Guid, usize> = BTreeMap::new();
    t.ids
        .iter()
        .map(|ids| {
            let Some(first) = ids.first() else { return String::new() };
            let guid = m.guid(*first);
            let n = seen.entry(guid).or_insert(0);
            *n += 1;
            if *n == 1 { guid.to_string() } else { format!("{guid}/{n}") }
        })
        .collect()
}

/// The totals as a row of cells, the word for them under the first column that has none.
fn totals(m: &Model, sc: &Schedule, t: &Table) -> Option<Vec<Cell>> {
    let sums = t.totals.as_ref()?;
    let mut row: Vec<Cell> = sums.iter().zip(&t.columns).map(|(v, c)| told(m.language, unit(m, c).0, v)).collect();
    if let Some(first) = row.first_mut().filter(|c| **c == Cell::Empty) {
        *first = Cell::Text(super::total_label(sc, t.ids.iter().map(Vec::len).sum(), &|w| m.language.word(w).to_string()));
    }
    Some(row)
}

/// The drop-downs' lists as they are gathered: each once, a column of a hidden sheet.
#[derive(Default)]
struct Lists {
    known: BTreeMap<Vec<String>, usize>,
    all: Vec<Vec<String>>,
}

impl Lists {
    fn source(&mut self, list: &[String]) -> Option<String> {
        let at = match self.known.get(list) {
            Some(at) => *at,
            None if self.all.len() < MAX_LISTS => {
                self.known.insert(list.to_vec(), self.all.len());
                self.all.push(list.to_vec());
                self.all.len() - 1
            }
            None => return None,
        };
        Some(format!("{}!{}", book::quoted(LISTS), book::fixed((0, at), (list.len().saturating_sub(1), at))))
    }

    fn rows(&self) -> Vec<Vec<Put>> {
        let deep = self.all.iter().map(Vec::len).max().unwrap_or(0);
        let said = |l: &Vec<String>, r: usize| l.get(r).map_or(Cell::Empty, |t| Cell::Text(t.clone()));
        (0..deep).map(|r| self.all.iter().map(|l| plain(said(l, r))).collect()).collect()
    }
}

fn plain(cell: Cell) -> Put {
    Put { cell, formula: None, style: 0 }
}

fn wrote(t: impl Into<String>) -> Put {
    plain(Cell::Text(t.into()))
}

/// What a column's drop-down offers a row's element: by its category, its family and the field.
type Offered = BTreeMap<(String, Option<String>, String), (Vec<String>, bool)>;

/// A stretch of rows with one list: its first and last row, the list, and whether nothing else may be typed there.
type Stretch = (usize, usize, Vec<String>, bool);

/// What a workbook is made of: its sheets, what the hidden one says of them, and the lists its drop-downs choose from.
#[derive(Default)]
struct Making {
    out: Book,
    memory: Vec<Vec<Put>>,
    lists: Lists,
}

/// Adds schedule `sc`, the workbook's `number`th, as a sheet, and what it says to the hidden one.
fn sheet(m: &Model, view: Option<Id>, sc: &Schedule, t: &Table, number: usize, making: &mut Making) {
    let Making { out, memory, lists } = making;
    let name = if sc.name.is_empty() { crate::commands::category(&sc.of) } else { sc.name.clone() };
    let name = out.free_name(&name);
    let guid = view.map(|id| m.guid(id).to_string()).unwrap_or_default();
    memory.push(vec![wrote("schedule"), plain(Cell::Number(number as f64)), wrote(guid), wrote(sc.name.clone()), wrote(sc.category())]);
    let units: Vec<(f64, &str)> = t.columns.iter().map(|c| unit(m, c)).collect();
    for (c, (per, _)) in t.columns.iter().zip(&units) {
        let kind = serde_json::to_value(c.kind).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
        memory.push(vec![wrote("column"), wrote(titled(m, c)), wrote(c.field.clone()), wrote(kind), plain(Cell::Number(*per))]);
    }
    let head = out.style(Style {
        bold: true,
        fill: Some(sc.appearance.heading.background.unwrap_or(HEADING)),
        wrap: true,
        ruled: true,
        ..Style::default()
    });
    // The key's own heading says which schedule the sheet is, whatever it is renamed to.
    let mut first = vec![Put { cell: Cell::Text(format!("{KEY} {number}")), formula: None, style: head }];
    first.extend(t.columns.iter().map(|c| Put { cell: Cell::Text(titled(m, c)), formula: None, style: head }));
    let mut widths: Vec<usize> = t.columns.iter().map(|c| titled(m, c).chars().count()).collect();
    let mut rows = vec![first];
    let formats: Vec<String> = t.columns.iter().map(|c| format_of(m, c, sc.suppress_zero)).collect();
    let mut stretches: Vec<Vec<Stretch>> = vec![Vec::new(); t.columns.len()];
    let mut offered: Offered = BTreeMap::new();
    let show = Show { units: m.units, display: &m.display, decimals: None, show_units: false, signs: None, rounding: None };
    let across = |a: Alignment, kind: Kind| match a {
        Alignment::Center => Some("center"),
        Alignment::Right => Some("right"),
        // A spreadsheet puts numbers at the right by itself, where their digits line up.
        Alignment::Left => matches!(kind, Kind::Text | Kind::YesNo | Kind::Image).then_some("left"),
    };
    let keys = keys(m, t);
    // Its rows as the sheet has them, its groups' headings and totals among them, and where each row stands there.
    let lines = t.lines();
    let mut stand = vec![0usize; t.rows.len()];
    for (at, line) in lines.iter().enumerate() {
        if let Line::Row(r) = line
            && let Some(s) = stand.get_mut(*r)
        {
            *s = at;
        }
    }
    // Each photo over its cell, its name, which is what comes back, under it.
    let photos: Vec<book::Placed> = (crate::photos::in_table(m, t).iter())
        .filter_map(|((r, c), picture)| Some(out.place(picture, stand.get(*r)? + 1, c + 1)))
        .collect();
    let pictured: BTreeSet<(usize, usize)> = photos.iter().map(|p| (p.row, p.col)).collect();
    let heights: BTreeMap<usize, f64> = photos.iter().map(|p| (p.row, book::PICTURE_ROW)).collect();
    let total_row = |key: &str, cells: Vec<Cell>, out: &mut Book| -> Vec<Put> {
        let put = |(i, (cell, c)): (usize, (Cell, &Column))| {
            let style = out.style(Style {
                bold: true,
                fill: sc.appearance.total.background,
                across: across(c.total_alignment, c.kind),
                format: formats.get(i).cloned().unwrap_or_default(),
                ..Style::default()
            });
            Put { cell, formula: None, style }
        };
        std::iter::once(wrote(key)).chain(cells.into_iter().zip(&t.columns).enumerate().map(put)).collect()
    };
    for (at, line) in lines.iter().enumerate() {
        let r = match line {
            Line::Row(r) => *r,
            // A group's heading or totals: nothing to type in, and nothing to read back.
            Line::Band(b) => {
                let said = t.bands.get(*b).map(|b| groups::row(m, &t.columns, b)).unwrap_or_default();
                let cells = said.iter().zip(&units).map(|(v, u)| told(m.language, u.0, v)).collect();
                rows.push(total_row(marked(t, *b), cells, out));
                continue;
            }
        };
        let (Some(row), Some(ids), Some(key)) = (t.rows.get(r), t.ids.get(r), keys.get(r)) else { continue };
        let e = ids.first().and_then(|id| m.elements.get(*id));
        let mut line = vec![wrote(key.clone())];
        let mut said = vec![wrote("row"), wrote(key.clone())];
        for (i, (c, v)) in t.columns.iter().zip(row).enumerate() {
            let cell = told(m.language, units.get(i).map_or(1.0, |u| u.0), v);
            let open = ids.first().is_some_and(|id| cells::editable(m, sc, *id, &c.field).is_ok());
            let look = cell_look(&sc.conditional, &c.field, c.kind, v, m.units);
            let wide = match &cell {
                Cell::Text(t) => t.lines().map(|l| l.chars().count()).max().unwrap_or(0),
                Cell::Number(_) => shown_formatted(show.clone(), c.kind, c.format.as_ref(), v).chars().count(),
                Cell::Empty => 0,
            };
            if let Some(w) = widths.get_mut(i) {
                *w = (*w).max(wide);
            }
            let style = out.style(Style {
                bold: look.bold,
                color: look.text_color.or((!open).then_some(READ_ONLY_INK)),
                fill: look.background.or((!open).then_some(READ_ONLY)),
                // A photo stands at its cell's left, and its name under it.
                across: if c.kind == Kind::Image { Some("left") } else { across(c.alignment, c.kind) },
                wrap: matches!(&cell, Cell::Text(t) if t.contains('\n')),
                format: formats.get(i).cloned().unwrap_or_default(),
                open,
                low: pictured.contains(&(at + 1, i + 1)),
                ..Style::default()
            });
            if let (true, Some(e), Some(id), Some(runs)) = (open, e, ids.first(), stretches.get_mut(i)) {
                let (list, only) = offered
                    .entry((m.filed_category(e).to_string(), e.family().map(|(f, _)| f.to_string()), c.field.clone()))
                    .or_insert_with(|| {
                        if c.kind == Kind::YesNo {
                            (["Yes", "No"].map(|w| m.language.word(w).to_string()).to_vec(), true)
                        } else {
                            (cells::choices(m, *id, &c.field), cells::one_of_its_choices(m, *id, &c.field))
                        }
                    });
                let room = runs.len() < MAX_STRETCHES;
                match runs.last_mut() {
                    Some((_, to, l, _)) if *to + 1 == at && l == list => *to = at,
                    _ if !list.is_empty() && room => runs.push((at, at, list.clone(), *only)),
                    _ => {}
                }
            }
            said.push(plain(cell.clone()));
            line.push(Put { cell, formula: None, style });
        }
        memory.push(said);
        if ids.len() > 1 {
            for some in ids.chunks(GUIDS) {
                let mut line = vec![wrote("elements"), wrote(key.clone())];
                line.extend(some.iter().map(|id| wrote(m.guid(*id).to_string())));
                memory.push(line);
            }
        }
        rows.push(line);
    }
    let mut choices = Vec::new();
    for (i, runs) in stretches.iter().enumerate() {
        // Rows sorted in the spreadsheet leave their drop-downs behind: only a column of one list insists on it.
        let one = matches!(runs.as_slice(), [(0, to, ..)] if to + 1 == lines.len());
        for (from, to, list, only) in runs {
            if let Some(source) = lists.source(list) {
                let cells = format!("{}:{}", book::place(from + 1, i + 1), book::place(to + 1, i + 1));
                choices.push(Choices { cells, source, only: *only && one });
            }
        }
    }
    let filter = (!t.rows.is_empty()).then(|| format!("A1:{}", book::place(lines.len(), t.columns.len())));
    if let Some(sums) = totals(m, sc, t) {
        let mut line = total_row(TOTAL, sums, out);
        for (i, put) in line.iter_mut().skip(1).enumerate() {
            // Added up in the spreadsheet too, where its column's cells are what the total adds: with groups' totals among them, not.
            put.formula = match put.cell {
                Cell::Number(sum) if t.bands.is_empty() => {
                    let of = |r: &Vec<Value>| r.get(i).and_then(Value::as_f64).unwrap_or(0.0) / units.get(i).map_or(1.0, |u| u.0);
                    let cells: f64 = t.rows.iter().map(of).sum();
                    (!t.rows.is_empty() && (cells - sum).abs() <= 1e-6 * sum.abs().max(1.0))
                        .then(|| format!("SUBTOTAL(109,{}:{})", book::place(1, i + 1), book::place(t.rows.len(), i + 1)))
                }
                _ => None,
            };
        }
        rows.push(line);
    }
    let mut wide = vec![None];
    // Room for the filter's button beside the heading.
    let photo = |i: usize| t.columns.get(i).is_some_and(|c| c.kind == Kind::Image);
    wide.extend(
        widths.iter().enumerate().map(|(i, w)| Some((*w as f64 + 4.0).clamp(if photo(i) { book::PICTURE_COLUMN } else { 8.0 }, 60.0))),
    );
    out.sheets.push(book::Sheet {
        name,
        hidden: false,
        widths: wide,
        rows,
        heights,
        pictures: photos,
        frozen: (1, 2),
        filter,
        choices,
        protected: true,
    });
}

/// The schedules `p` names under `schedules` (one, or a list), each with its element where it has one.
fn chosen(c: &str, m: &Model, p: &Value) -> Result<Vec<(Option<Id>, Schedule)>, String> {
    let named: Vec<&Value> = match p.get("schedules") {
        None | Some(Value::Null) => return Err(bad(c, "`schedules` is required: a schedule's name, id or category, or a list of them")),
        Some(Value::Array(a)) => a.iter().collect(),
        Some(v) => vec![v],
    };
    if named.is_empty() || named.len() > MAX_SCHEDULES {
        return Err(bad(c, format!("`schedules` names 1 to {MAX_SCHEDULES} schedules")));
    }
    named.into_iter().map(|v| cells::find_schedule(m, v).ok_or_else(|| bad(c, format!("there's no schedule {v}")))).collect()
}

/// The `schedule_export` command.
pub(crate) fn schedule_export(s: &mut Session, p: &Value) -> R {
    let c = "schedule_export";
    only(c, p, &["path", "schedules", "separator", "quotes", "headings", "title", "totals", "guids", "values", "decimal_comma"])?;
    let path = string(c, p, "path")?.ok_or_else(|| bad(c, "`path` is required"))?;
    let m = &*s.model;
    let chosen = chosen(c, m, p)?;
    let mut tables = Vec::new();
    let mut rows = 0;
    for (view, sc) in chosen {
        let t = table_kept(m, view, &sc).map_err(|e| bad(c, e))?;
        rows += t.rows.len();
        if rows > MAX_ROWS || t.columns.len() > MAX_COLUMNS {
            return Err(bad(c, format!("a file holds up to {MAX_ROWS} rows and {MAX_COLUMNS} columns; {} goes past that", sc.name)));
        }
        tables.push((view, sc, t));
    }
    let lower = path.to_lowercase();
    let bytes = if lower.ends_with(".xlsx") {
        for key in ["separator", "quotes", "headings", "title", "totals", "guids", "values", "decimal_comma"] {
            if p.get(key).is_some_and(|v| !v.is_null()) {
                return Err(bad(c, format!("`{key}` is for a .csv or a .txt")));
            }
        }
        workbook(m, &tables)
    } else if lower.ends_with(".csv") || lower.ends_with(".txt") {
        match tables.as_slice() {
            [(_, sc, t)] => text_file(c, m, sc, t, p, lower.ends_with(".txt"))?,
            _ => return Err(bad(c, "a text file holds one schedule; an .xlsx holds several")),
        }
    } else {
        return Err(bad(c, format!("{path}: a path ending .xlsx, .csv or .txt")));
    };
    std::fs::write(&path, bytes).map_err(|e| bad(c, format!("{path}: {e}")))?;
    let wrote: Vec<Value> = tables.iter().map(|(_, sc, t)| json!({"schedule": sc.name, "rows": t.rows.len()})).collect();
    Ok(json!({"path": path, "schedules": wrote}))
}

fn workbook(m: &Model, tables: &[(Option<Id>, Schedule, Arc<Table>)]) -> Vec<u8> {
    let mut making = Making::default();
    // The first look is the plain one.
    making.out.style(Style::default());
    making.memory.push(vec![wrote(MARK), plain(Cell::Number(LAYOUT))]);
    for (i, (view, sc, t)) in tables.iter().enumerate() {
        sheet(m, *view, sc, t, i + 1, &mut making);
    }
    let Making { mut out, memory, lists } = making;
    let hidden = |name: &str, rows| book::Sheet { name: name.into(), hidden: true, rows, ..book::Sheet::default() };
    out.sheets.push(hidden(LISTS, lists.rows()));
    out.sheets.push(hidden(MEMORY, memory));
    out.write()
}

/// A schedule as lines of text, as `p` asks for them.
fn text_file(c: &str, m: &Model, sc: &Schedule, t: &Table, p: &Value, txt: bool) -> Result<Vec<u8>, String> {
    let sep = match string(c, p, "separator")?.as_deref() {
        None if txt => '\t',
        None | Some("," | "comma") => ',',
        Some(";" | "semicolon") => ';',
        Some("\t" | "tab") => '\t',
        Some(" " | "space") => ' ',
        Some("|" | "bar") => '|',
        Some(s) => return Err(bad(c, format!("`separator` is comma, semicolon, tab, space or bar, not `{s}`"))),
    };
    let quotes = string(c, p, "quotes")?.unwrap_or_else(|| "needed".into());
    if !["needed", "all", "none"].contains(&quotes.as_str()) {
        return Err(bad(c, format!("`quotes` is needed, all or none, not `{quotes}`")));
    }
    let shown = match string(c, p, "values")?.as_deref() {
        None | Some("exact") => false,
        Some("shown") => true,
        Some(v) => return Err(bad(c, format!("`values` is exact or shown, not `{v}`"))),
    };
    let or = |key: &str, or: bool| if p.get(key).is_none_or(Value::is_null) { Ok(or) } else { flag(c, p, key) };
    let (headings, title, sums, guids) = (or("headings", true)?, or("title", false)?, or("totals", true)?, or("guids", true)?);
    let comma = or("decimal_comma", false)?;
    if comma && sep == ',' && quotes == "none" {
        return Err(bad(c, "a decimal comma needs another separator, or quotes"));
    }
    let mut out = String::new();
    let mut line = |cells: Vec<String>| {
        for (i, cell) in cells.into_iter().enumerate() {
            if i > 0 {
                out.push(sep);
            }
            if quotes == "none" {
                out.push_str(&cell.replace([sep, '\n', '\r'], " "));
            } else if quotes == "all" || cell.contains([sep, '"', '\n', '\r']) {
                out.push_str(&format!("\"{}\"", cell.replace('"', "\"\"")));
            } else {
                out.push_str(&cell);
            }
        }
        out.push_str("\r\n");
    };
    let text = |cell: Cell| match cell {
        Cell::Empty => String::new(),
        Cell::Number(x) if comma => x.to_string().replace('.', ","),
        Cell::Number(x) => x.to_string(),
        // What a spreadsheet would run is text.
        Cell::Text(t) if t.starts_with(['=', '+', '-', '@', '\t', '\r']) => format!("'{t}"),
        Cell::Text(t) => t,
    };
    if title {
        line(vec![text(Cell::Text(sc.name.clone()))]);
    }
    if headings {
        let key = guids.then(|| KEY.to_string());
        line(key.into_iter().chain(t.columns.iter().map(|c| text(Cell::Text(titled(m, c))))).collect());
    }
    let show = Show { units: m.units, display: &m.display, decimals: None, show_units: true, signs: None, rounding: None };
    let said = |c: &Column, v: &Value| {
        if shown && v.is_number() {
            shown_formatted(show.clone(), c.kind, c.format.as_ref(), v)
        } else {
            text(told(m.language, unit(m, c).0, v))
        }
    };
    let keys = keys(m, t);
    for l in t.lines() {
        let (key, row) = match l {
            Line::Row(r) => (keys.get(r).cloned(), t.rows.get(r).cloned()),
            Line::Band(b) => (Some(marked(t, b).to_string()), t.bands.get(b).map(|b| groups::row(m, &t.columns, b))),
        };
        let cells = row.unwrap_or_default();
        line(guids.then(|| key.unwrap_or_default()).into_iter().chain(t.columns.iter().zip(&cells).map(|(c, v)| said(c, v))).collect());
    }
    if sums && let Some(row) = totals(m, sc, t) {
        line(guids.then(|| TOTAL.to_string()).into_iter().chain(row.into_iter().map(text)).collect());
    }
    // The mark by which a spreadsheet knows it for UTF-8.
    Ok(format!("\u{feff}{out}").into_bytes())
}

/// A column of a file: where it is on its sheet, its field, what it holds, and what one of its unit is.
struct Along {
    at: usize,
    /// Its place among the schedule's columns when it was written.
    was: usize,
    field: String,
    kind: Kind,
    per: f64,
}

/// A schedule as a file has it.
struct Sheet {
    name: String,
    schedule: Schedule,
    key_at: usize,
    /// Its rows under the headings, by their place.
    rows: Vec<(usize, Vec<Said>)>,
    columns: Vec<Along>,
    /// What each row said when the file was written, by its key; what the project says now, for a file that keeps none.
    base: BTreeMap<String, Vec<Said>>,
    /// The elements of a row that lists several.
    elements: BTreeMap<String, Vec<Guid>>,
    /// Whether `base` is of when the file was written, so what the project changed since can be told.
    dated: bool,
}

/// What the hidden sheet says of one schedule.
#[derive(Default)]
struct Kept {
    guid: String,
    name: String,
    category: String,
    /// Heading, field, kind and unit.
    columns: Vec<(String, String, Kind, f64)>,
    base: BTreeMap<String, Vec<Said>>,
    elements: BTreeMap<String, Vec<Guid>>,
}

fn remembered(rows: Vec<(usize, Vec<Said>)>) -> Result<BTreeMap<usize, Kept>, String> {
    let mut rows = rows.into_iter().map(|(_, cells)| cells);
    let first = rows.next().unwrap_or_default();
    if first.first().map(Said::text).as_deref() != Some(MARK) {
        return Err("its hidden sheet isn't one BIMCraft wrote".into());
    }
    if !matches!(first.get(1), Some(Said::Number(n)) if *n <= LAYOUT) {
        return Err("a newer BIMCraft wrote it; open it with that one".into());
    }
    let mut out: BTreeMap<usize, Kept> = BTreeMap::new();
    let mut now = 0;
    for mut cells in rows {
        let text = |i: usize| cells.get(i).map(Said::text).unwrap_or_default();
        match text(0).as_str() {
            "schedule" => {
                now = text(1).parse().unwrap_or(0);
                out.insert(now, Kept { guid: text(2), name: text(3), category: text(4), ..Kept::default() });
            }
            "column" => {
                let kind = serde_json::from_value(json!(text(3))).unwrap_or(Kind::Text);
                let per = match cells.get(4) {
                    Some(Said::Number(x)) if *x > 0.0 => *x,
                    _ => 1.0,
                };
                let column = (text(1), text(2), kind, per);
                if let Some(k) = out.get_mut(&now) {
                    k.columns.push(column);
                }
            }
            "row" => {
                let key = text(1);
                if let Some(k) = out.get_mut(&now) {
                    k.base.insert(key, cells.drain(..).skip(2).collect());
                }
            }
            "elements" => {
                let key = text(1);
                let guids = cells.iter().skip(2).filter_map(|c| Guid::parse(&c.text()));
                if let Some(k) = out.get_mut(&now) {
                    k.elements.entry(key).or_default().extend(guids);
                }
            }
            _ => {}
        }
    }
    Ok(out)
}

/// The columns of `known` (heading, field, kind, unit) by the headings `row` has them under, wherever they were moved to.
fn found(row: &[Said], known: &[(String, String, Kind, f64)], unknown: &mut Vec<String>) -> Vec<Along> {
    let mut out: Vec<Along> = Vec::new();
    for (at, cell) in row.iter().enumerate() {
        let heading = cell.text();
        if heading.trim().is_empty() || heading.starts_with(KEY) {
            continue;
        }
        let was = known.iter().enumerate().position(|(i, (h, ..))| *h == heading && !out.iter().any(|a| a.was == i));
        match was.and_then(|i| Some((i, known.get(i)?))) {
            Some((was, (_, field, kind, per))) => out.push(Along { at, was, field: field.clone(), kind: *kind, per: *per }),
            None => unknown.push(heading),
        }
    }
    out
}

/// The schedules of a workbook [`workbook`] wrote.
fn from_workbook(m: &Model, sheets: Vec<book::Read>, left_out: &mut Vec<String>) -> Result<Option<Vec<Sheet>>, String> {
    let (memory, seen): (Vec<_>, Vec<_>) = sheets.into_iter().partition(|s| s.name == MEMORY);
    let Some(memory) = memory.into_iter().next() else { return Ok(None) };
    let mut kept = remembered(memory.rows)?;
    let mut out = Vec::new();
    for s in seen.into_iter().filter(|s| s.name != LISTS) {
        let headed = s.rows.iter().take(HEADINGS_WITHIN).enumerate().find_map(|(i, (_, row))| {
            let (at, n) =
                row.iter().enumerate().find_map(|(at, c)| Some((at, c.text().strip_prefix(KEY)?.trim().parse::<usize>().ok()?)))?;
            Some((i, at, n))
        });
        let Some((i, key_at, n)) = headed else {
            left_out.push(format!("sheet `{}`: it has no column that says which element a row is", s.name));
            continue;
        };
        let Some(k) = kept.remove(&n) else {
            left_out.push(format!("sheet `{}`: a copy of another sheet of the file", s.name));
            continue;
        };
        let by_guid = Guid::parse(&k.guid).and_then(|g| m.elements.id(g)).map(|id| json!(id));
        let schedule = [by_guid, (!k.name.is_empty()).then(|| json!(k.name)), Some(json!(k.category))]
            .into_iter()
            .flatten()
            .find_map(|v| cells::find_schedule(m, &v))
            .filter(|(_, sc)| sc.category() == k.category);
        let Some((_, schedule)) = schedule else {
            left_out.push(format!("sheet `{}`: the project has no schedule `{}`", s.name, k.name));
            continue;
        };
        let mut unknown = Vec::new();
        let columns = found(s.rows.get(i).map_or(&[][..], |r| &r.1), &k.columns, &mut unknown);
        left_out.extend(unknown.into_iter().map(|h| format!("sheet `{}`: column `{h}` isn't the schedule's", s.name)));
        let rows = s.rows.into_iter().skip(i + 1).collect();
        out.push(Sheet { name: s.name, schedule, key_at, rows, columns, base: k.base, elements: k.elements, dated: true });
    }
    Ok(Some(out))
}

/// A table with a column of GUIDs, as [`text_file`] writes one, for schedule `named`: held to what the project says now.
fn from_table(m: &Model, rows: Vec<(usize, Vec<Said>)>, named: Option<&Value>, left_out: &mut Vec<String>) -> Result<Sheet, String> {
    let named = named.ok_or("it doesn't say which schedule it is of: give `schedule`")?;
    let (view, schedule) = cells::find_schedule(m, named).ok_or_else(|| format!("there's no schedule {named}"))?;
    let (i, key_at) = rows
        .iter()
        .take(HEADINGS_WITHIN)
        .enumerate()
        .find_map(|(i, (_, row))| Some((i, row.iter().position(|c| c.text().trim() == KEY)?)))
        .ok_or_else(|| format!("it has no `{KEY}` column to say which element a row is; `schedule_export` writes one"))?;
    let t = table_kept(m, view, &schedule)?;
    let known: Vec<(String, String, Kind, f64)> = rows.get(i).map_or(Vec::new(), |(_, row)| {
        let mut left: Vec<&Column> = t.columns.iter().collect();
        row.iter()
            .filter_map(|cell| {
                let heading = cell.text();
                let bare = heading.trim_end().strip_suffix(')').and_then(|h| h.rsplit_once(" ("));
                // Its heading or its field's name, with a unit or without: then it is in the project's.
                let at = left.iter().position(|c| {
                    let is = |h: &str| h == c.heading || h == c.field;
                    is(heading.trim()) || bare.is_some_and(|(h, u)| is(h) && unit_said(c.kind, u).is_some())
                })?;
                let c = left.remove(at);
                let per = bare.and_then(|(_, u)| unit_said(c.kind, u)).unwrap_or_else(|| unit(m, c).0);
                Some((heading, c.field.clone(), c.kind, per))
            })
            .collect()
    });
    let mut unknown = Vec::new();
    let columns = found(rows.get(i).map_or(&[][..], |r| &r.1), &known, &mut unknown);
    left_out.extend(unknown.into_iter().map(|h| format!("column `{h}` isn't the schedule's")));
    let place: Vec<Option<usize>> = known.iter().map(|(_, f, ..)| t.columns.iter().position(|c| c.field == *f)).collect();
    let said = |cell: Cell| match cell {
        Cell::Empty => Said::Empty,
        Cell::Text(t) => Said::Text(t),
        Cell::Number(x) => Said::Number(x),
    };
    let (mut base, mut elements) = (BTreeMap::new(), BTreeMap::new());
    for ((row, ids), key) in t.rows.iter().zip(&t.ids).zip(keys(m, &t)) {
        let of = |i: Option<usize>, per: f64| i.and_then(|i| row.get(i)).map_or(Said::Empty, |v| said(told(m.language, per, v)));
        base.insert(key.clone(), known.iter().zip(&place).map(|((.., per), i)| of(*i, *per)).collect());
        elements.insert(key, ids.iter().map(|id| m.guid(*id)).collect());
    }
    Ok(Sheet {
        name: schedule.name.clone(),
        schedule,
        key_at,
        rows: rows.into_iter().skip(i + 1).collect(),
        columns,
        base,
        elements,
        dated: false,
    })
}

/// A number a text says, its decimals after a point or a comma.
fn number(t: &str) -> Option<f64> {
    let t = t.trim().replace(['\u{a0}', ' '], "");
    let t = if t.contains('.') { t.replace(',', "") } else { t.replace(',', ".") };
    t.parse::<f64>().ok().filter(|x| x.is_finite())
}

/// What a cell says, as the model keeps it: a number in mm, m² or m³, whatever the file's unit.
pub(crate) fn meant(m: &Model, kind: Kind, per: f64, said: &Said) -> Result<Value, String> {
    let measured = kind.numeric();
    match said {
        Said::Empty => Ok(Value::Null),
        Said::Error(e) => Err(format!("the cell holds the error {e}")),
        Said::Number(x) if measured => Ok(json!(tidy(x * per))),
        Said::Number(x) if kind == Kind::YesNo && (*x == 0.0 || *x == 1.0) => Ok(json!(*x == 1.0)),
        Said::Number(x) if kind == Kind::YesNo => Err(format!("`{x}` is neither yes nor no")),
        Said::YesNo(b) if kind == Kind::YesNo => Ok(json!(b)),
        Said::YesNo(_) if measured => Err(format!("`{}` is no number", said.text())),
        Said::Text(t) if measured && number(t).is_some() => Ok(json!(tidy(number(t).unwrap_or(0.0) * per))),
        // A photo comes back by its name: one the project has already.
        said if kind == Kind::Image => {
            let text = said.text();
            let id = crate::photos::named(m, text.trim())?;
            Ok(m.images.get(id).map_or(Value::Null, |p| json!(p.name())))
        }
        said => typed(m, kind, &json!(said.text())),
    }
}

/// Whether two cells of a file say one thing.
fn alike(a: &Said, b: &Said) -> bool {
    match (a, b) {
        (Said::Number(a), Said::Number(b)) => (a - b).abs() <= 1e-9 * a.abs().max(1.0),
        (Said::Number(n), Said::Text(t)) | (Said::Text(t), Said::Number(n)) => *t == n.to_string(),
        _ => a == b || (a.is_empty() && b.is_empty()),
    }
}

/// Whether two values of a field are one: no value and an empty text are, and an unset yes or no is a no.
fn same(a: &Value, b: &Value) -> bool {
    let none = |v: &Value| v.is_null() || v.as_str() == Some("") || v.as_bool() == Some(false);
    match (a.as_f64(), b.as_f64()) {
        (Some(a), Some(b)) => (a - b).abs() <= 1e-6 * a.abs().max(1.0),
        _ => a == b || (none(a) && none(b)),
    }
}

/// A cell typed over in the file.
struct Change {
    /// Its sheet among the file's, and its cell there.
    sheet: usize,
    at: String,
    /// What its row is called.
    row: String,
    ids: Vec<Id>,
    field: String,
    kind: Kind,
    was: Value,
    file: Value,
    now: Value,
    /// Whether the project changed it too since the file was written.
    conflict: bool,
}

impl Change {
    fn json(&self) -> Value {
        json!({"at": self.at, "row": self.row, "elements": self.ids, "field": self.field, "kind": self.kind,
               "was": self.was, "file": self.file, "now": self.now})
    }
}

/// What a file asks for: its changes, and what can't be done with it.
#[derive(Default)]
struct Asked {
    changes: Vec<Change>,
    refused: Vec<Value>,
    gone: Vec<Value>,
    new: Vec<Value>,
    left_out: Vec<String>,
    /// Rows of the schedules that were taken out of the file.
    absent: usize,
    unchanged: usize,
}

/// What the rows of sheet `i` change.
fn compare(m: &Model, i: usize, s: &Sheet, rooms: &Rooms, asked: &mut Asked) {
    let place = |r: usize, c: usize| format!("{}!{}", s.name, book::place(r, c));
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    // What a row is called: the first thing it said when the file was written, else the first it says now.
    let named = |key: &str, cells: &[Said]| {
        let base = s.base.get(key).and_then(|b| s.columns.iter().filter_map(|a| b.get(a.was)).find(|c| !c.is_empty()));
        base.or_else(|| s.columns.iter().filter_map(|a| cells.get(a.at)).find(|c| !c.is_empty())).map(Said::text).unwrap_or_default()
    };
    for (r, cells) in &s.rows {
        let key = cells.get(s.key_at).map(Said::text).unwrap_or_default();
        let key = key.trim();
        if key == TOTAL || key == OPENS || cells.iter().all(Said::is_empty) {
            continue;
        }
        let row = named(key, cells);
        if key.is_empty() {
            // One with nothing under the schedule's own columns is a note of the user's.
            if !row.is_empty() && asked.new.len() < MAX_NAMED {
                asked.new.push(json!({"at": place(*r, s.key_at), "row": row}));
            }
            continue;
        }
        let guids = match s.elements.get(key) {
            Some(all) => all.clone(),
            None => Guid::parse(key.split('/').next().unwrap_or(key)).into_iter().collect(),
        };
        let ids: Vec<Id> = guids.iter().filter_map(|g| m.elements.id(*g)).collect();
        let base = s.base.get(key);
        if ids.is_empty() {
            if asked.gone.len() < MAX_NAMED {
                asked.gone.push(json!({"at": place(*r, s.key_at), "row": row}));
            }
            continue;
        }
        let copied = seen.insert(key.to_string(), *r);
        for a in &s.columns {
            let empty = Said::Empty;
            let said = cells.get(a.at).unwrap_or(&empty);
            let was = base.and_then(|b| b.get(a.was));
            if was.is_some_and(|w| alike(said, w)) || (base.is_some() && was.is_none() && said.is_empty()) {
                asked.unchanged += 1;
                continue;
            }
            let at = place(*r, a.at);
            let mut no =
                |why: String| asked.refused.push(json!({"at": at, "row": row, "field": a.field, "file": said.text(), "reason": why}));
            if let Some(first) = copied {
                no(format!("a copy of row {}, whose element it would change again", first + 1));
                continue;
            }
            if let Some(Err(why)) = ids.first().map(|id| cells::editable(m, &s.schedule, *id, &a.field)) {
                no(why.into());
                continue;
            }
            let file = match meant(m, a.kind, a.per, said) {
                Ok(v) => v,
                Err(why) => {
                    no(why);
                    continue;
                }
            };
            let mut each = ids.iter().map(|id| field_value_with(m, *id, &a.field, rooms).map_or(Value::Null, |(_, v)| v));
            let now = each.next().unwrap_or(Value::Null);
            let varied = each.any(|v| !same(&v, &now));
            if !varied && same(&file, &now) {
                asked.unchanged += 1;
                continue;
            }
            let before = was.and_then(|w| meant(m, a.kind, a.per, w).ok());
            // A row of several elements says nothing of what each of them was where they differed.
            let conflict = s.dated && !varied && before.as_ref().is_some_and(|b| !same(b, &now) && (ids.len() == 1 || !b.is_null()));
            asked.changes.push(Change {
                sheet: i,
                at,
                row: row.clone(),
                ids: ids.clone(),
                field: a.field.clone(),
                kind: a.kind,
                was: before.unwrap_or_else(|| now.clone()),
                file,
                now: if varied { Value::Null } else { now },
                conflict,
            });
        }
    }
    asked.absent += s.base.keys().filter(|k| !k.is_empty() && !seen.contains_key(*k)).count();
}

/// The cells of `key`, a list of them as the file names them: `Doors!C5`.
fn cells_named(c: &str, p: &Value, key: &str) -> Result<BTreeSet<String>, String> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(BTreeSet::new()),
        Some(v) => serde_json::from_value(v.clone()).map_err(|_| bad(c, format!("`{key}` is a list of the file's cells, as `Doors!C5`"))),
    }
}

/// The `schedule_import` command.
pub(crate) fn schedule_import(s: &mut Session, p: &Value) -> R {
    let c = "schedule_import";
    only(c, p, &["path", "schedule", "dry_run", "resolve", "take", "leave"])?;
    let path = string(c, p, "path")?.ok_or_else(|| bad(c, "`path` is required"))?;
    let dry_run = flag(c, p, "dry_run")?;
    let files = match string(c, p, "resolve")?.as_deref() {
        None | Some("project") => false,
        Some("file") => true,
        Some(v) => return Err(bad(c, format!("`resolve` is project or file, not `{v}`"))),
    };
    let (take, leave) = (cells_named(c, p, "take")?, cells_named(c, p, "leave")?);
    let m = Arc::clone(&s.model);
    let named = p.get("schedule").filter(|v| !v.is_null());
    let lower = path.to_lowercase();
    let bytes = bytes_of(&path).map_err(|e| bad(c, e))?;
    let mut asked = Asked::default();
    let of_file = |e: String| bad(c, format!("{path}: {e}"));
    let sheets = if lower.ends_with(".xlsx") {
        let read = book::read(&bytes).map_err(of_file)?;
        let first = read.iter().find(|s| !s.hidden).cloned();
        match from_workbook(&m, read, &mut asked.left_out).map_err(of_file)? {
            Some(sheets) => sheets,
            None => {
                let first = first.ok_or_else(|| of_file("it has no sheet in sight".into()))?;
                vec![from_table(&m, first.rows, named, &mut asked.left_out).map_err(of_file)?]
            }
        }
    } else if lower.ends_with(".csv") || lower.ends_with(".txt") {
        let rows = read_separated(&decode(&bytes)).into_iter().enumerate();
        let said = |t: String| if t.is_empty() { Said::Empty } else { Said::Text(t) };
        let rows = rows.map(|(i, row)| (i, row.into_iter().map(said).collect())).collect();
        vec![from_table(&m, rows, named, &mut asked.left_out).map_err(of_file)?]
    } else {
        return Err(bad(c, format!("{path}: a path ending .xlsx, .csv or .txt")));
    };
    let rooms = Rooms::new(&m);
    for (i, sheet) in sheets.iter().enumerate() {
        compare(&m, i, sheet, &rooms, &mut asked);
    }
    for at in take.iter().chain(&leave) {
        if !asked.changes.iter().any(|x| x.at == *at) {
            return Err(bad(c, format!("`{at}` isn't a cell the file changes")));
        }
    }
    // One element's field typed two ways, on two sheets.
    let mut given: BTreeMap<(Id, &str), &Change> = BTreeMap::new();
    let (mut write, mut conflicts, mut left): (Vec<&Change>, Vec<Value>, Vec<Value>) = (Vec::new(), Vec::new(), Vec::new());
    for x in &asked.changes {
        if leave.contains(&x.at) {
            left.push(x.json());
        } else if x.conflict && !files && !take.contains(&x.at) {
            conflicts.push(x.json());
        } else if let Some(first) = x.ids.iter().find_map(|id| given.get(&(*id, x.field.as_str()))).filter(|f| !same(&f.file, &x.file)) {
            let why = format!("{} gives the same element another value", first.at);
            asked.refused.push(json!({"at": x.at, "row": x.row, "field": x.field, "file": x.file, "reason": why}));
        } else {
            given.extend(x.ids.iter().map(|id| ((*id, x.field.as_str()), x)));
            write.push(x);
        }
    }
    let (mut changed, mut types, mut wrote) = (Vec::new(), Vec::new(), 0);
    for (i, sheet) in sheets.iter().enumerate() {
        let of: Vec<&&Change> = write.iter().filter(|x| x.sheet == i).collect();
        if of.is_empty() {
            continue;
        }
        let set: Vec<Value> = of.iter().map(|x| json!({"ids": x.ids, "field": x.field, "value": x.file})).collect();
        let done = cells::write_cells(s, c, &sheet.schedule, &set)?;
        // Why each cell wasn't written, by its place in `set`; the first reason of a row of several elements.
        let mut why: BTreeMap<usize, String> = BTreeMap::new();
        for r in &done.refused {
            if let Some(n) = r.get("set").and_then(Value::as_u64).and_then(|n| usize::try_from(n).ok()) {
                why.entry(n).or_insert_with(|| r.get("reason").and_then(Value::as_str).unwrap_or_default().to_string());
            }
        }
        wrote += done.changed.len();
        for (n, x) in of.iter().enumerate() {
            match why.get(&n) {
                Some(why) => asked.refused.push(json!({"at": x.at, "row": x.row, "field": x.field, "file": x.file, "reason": why})),
                None => changed.push(x.json()),
            }
        }
        types.extend(done.types);
    }
    if dry_run || wrote == 0 {
        s.model = m;
    }
    let of: Vec<Value> = sheets.iter().map(|x| json!({"sheet": x.name, "schedule": x.schedule.name})).collect();
    Ok(json!({
        "path": path, "sheets": of, "changed": changed, "conflicts": conflicts, "left": left, "refused": asked.refused, "types": types,
        "gone": asked.gone, "new_rows": asked.new, "absent_rows": asked.absent, "unchanged": asked.unchanged, "left_out": asked.left_out,
        "dry_run": dry_run,
    }))
}
