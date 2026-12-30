//! Style overrides ([`crate::model::Schedule::overrides`]): how one row, one column or one cell of a schedule is lettered, filled and
//! ruled. A row is known by its element's GUID, or in a grouped schedule by its group's values, so it keeps its style wherever it
//! sorts. A cell's own goes over its row's, that over the conditional formats, and those over its column's.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::register::field_of;
use super::{Alignment, CellLook, Column, ConditionalFormat, Field, MAX_TEXT, ROW_HEIGHT_MM, Table, holds_as, natural};
use crate::ids::Guid;
use crate::model::{Id, Model, Schedule};

/// The most overrides a schedule has.
pub const MAX_OVERRIDES: usize = 5_000;

/// Where a conditional format shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum On {
    /// On sheets and in what is made of them.
    Sheet,
    /// In the grid on screen.
    Screen,
}

/// The style of a row, a column or a cell: what it leaves out stays as it was.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Override {
    /// The row of this element.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub element: Option<Guid>,
    /// The row of a grouped schedule whose sort fields have these values, in turn.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub group: Vec<Value>,
    /// The column of this field; with a row, the one cell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_color: Option<[u8; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<[u8; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bold: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alignment: Option<Alignment>,
    /// The line style drawn round each of its cells.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border: Option<String>,
    /// A row's height on paper, mm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height_mm: Option<f64>,
}

impl Override {
    fn of_row(&self) -> bool {
        self.element.is_some() || !self.group.is_empty()
    }

    /// Whether it says nothing of how its cells look.
    pub fn is_plain(&self) -> bool {
        self.text_type.is_none()
            && self.text_color.is_none()
            && self.background.is_none()
            && self.bold.is_none()
            && self.alignment.is_none()
            && self.border.is_none()
            && self.height_mm.is_none()
    }

    /// Whether it is of the same row, column or cell as `other`.
    pub fn same_place(&self, other: &Override) -> bool {
        self.element == other.element && self.group == other.group && self.field == other.field
    }

    /// Puts what it says over `look`.
    fn over(&self, look: &mut CellLook) {
        if let Some(c) = self.text_color {
            look.text_color = Some(c);
        }
        if let Some(c) = self.background {
            look.background = Some(c);
        }
        if let Some(b) = self.bold {
            look.bold = b;
        }
        if let Some(a) = self.alignment {
            look.alignment = Some(a);
        }
        if let Some(t) = &self.text_type {
            look.text_type = Some(t.clone());
        }
        if let Some(b) = &self.border {
            look.border = Some(b.clone());
        }
    }
}

/// What is wrong with `sc`'s overrides, whose fields are `fields`.
pub(super) fn check(m: &Model, sc: &Schedule, fields: &[Field]) -> Result<(), String> {
    if sc.overrides.len() > MAX_OVERRIDES {
        return Err(format!("it has {} style overrides; a schedule has up to {MAX_OVERRIDES}", sc.overrides.len()));
    }
    for (i, o) in sc.overrides.iter().enumerate() {
        let who = format!("override {}", i + 1);
        if !o.of_row() && o.field.is_none() {
            return Err(format!("{who}: it names no row (`element` or `group`) and no column (`field`)"));
        }
        if o.element.is_some() && !o.group.is_empty() {
            return Err(format!("{who}: a row is an `element`'s or a `group`'s, not both"));
        }
        if o.group.len() > sc.sort.len().max(1) || o.group.iter().any(|v| v.is_array() || v.is_object()) {
            return Err(format!("{who}: `group` is the values of its {} sort fields, in turn", sc.sort.len()));
        }
        if o.group.iter().filter_map(Value::as_str).any(|s| s.chars().count() > MAX_TEXT) {
            return Err(format!("{who}: a value of `group` is up to {MAX_TEXT} characters"));
        }
        if let Some(f) = o.field.as_ref().filter(|n| !fields.iter().any(|f| f.name == **n)) {
            return Err(format!("{who}: `{f}` isn't a field it shows"));
        }
        if let Some(t) = o.text_type.as_ref().filter(|t| !m.text_types.contains_key(*t)) {
            return Err(format!("{who}: there's no text type `{t}`"));
        }
        if let Some(b) = o.border.as_ref().filter(|b| !m.line_styles.contains_key(*b)) {
            return Err(format!("{who}: there's no line style `{b}`"));
        }
        if let Some(h) = o.height_mm {
            if !o.of_row() || o.field.is_some() {
                return Err(format!("{who}: `height_mm` is a whole row's"));
            }
            if !(h.is_finite() && ROW_HEIGHT_MM.contains(&h)) {
                return Err(format!("{who}: a height is {} to {} mm on paper, not {h}", ROW_HEIGHT_MM.start(), ROW_HEIGHT_MM.end()));
            }
        }
    }
    Ok(())
}

/// A schedule's looks, sorted out once for all its rows.
pub struct Dress<'a> {
    m: &'a Model,
    conditional: Vec<&'a ConditionalFormat>,
    columns: BTreeMap<&'a str, Vec<&'a Override>>,
    elements: HashMap<Id, Vec<&'a Override>>,
    groups: Vec<&'a Override>,
}

/// Whether two values of a group are the same.
fn equal(a: &Value, b: &Value) -> bool {
    natural(a, b) == std::cmp::Ordering::Equal
}

impl<'a> Dress<'a> {
    /// The looks of `sc` where it shows `on`.
    pub fn of(m: &'a Model, sc: &'a Schedule, on: On) -> Dress<'a> {
        let mut out = Dress {
            m,
            conditional: sc.conditional.iter().filter(|r| r.on.is_none_or(|o| o == on)).collect(),
            columns: BTreeMap::new(),
            elements: HashMap::new(),
            groups: Vec::new(),
        };
        for o in &sc.overrides {
            match (o.element, &o.field) {
                // A row whose element is deleted has no row; its style waits for an undo.
                (Some(g), _) => {
                    if let Some(id) = m.elements.id(g) {
                        out.elements.entry(id).or_default().push(o);
                    }
                }
                _ if !o.group.is_empty() => out.groups.push(o),
                (None, Some(f)) => out.columns.entry(f.as_str()).or_default().push(o),
                (None, None) => {}
            }
        }
        // A cell's own after its row's.
        for list in out.elements.values_mut() {
            list.sort_by_key(|o| o.field.is_some());
        }
        out.groups.sort_by_key(|o| o.field.is_some());
        out
    }

    /// Its overrides alone, no conditional format: what the grid shows of them while it isn't drawn as on a sheet.
    pub fn plain(mut self) -> Dress<'a> {
        self.conditional.clear();
        self
    }

    /// The overrides of row `j` of `t`, whole rows' first.
    fn own(&self, t: &Table, j: usize) -> Vec<&'a Override> {
        if let Some(group) = t.groups.get(j) {
            let named = |o: &&&Override| o.group.len() <= group.len() && o.group.iter().zip(group).all(|(a, b)| equal(a, b));
            return self.groups.iter().filter(named).copied().collect();
        }
        t.ids.get(j).and_then(|ids| ids.first()).and_then(|id| self.elements.get(id)).cloned().unwrap_or_default()
    }

    /// How each cell of row `j` of `t`, holding `row`, looks; the grand total's where `j` is past its rows.
    pub fn row(&self, t: &Table, j: usize, row: &[Value]) -> Vec<CellLook> {
        let elements = j < t.rows.len();
        let own = if elements { self.own(t, j) } else { Vec::new() };
        let holds_here = |r: &ConditionalFormat, c: &Column, v: &Value| match &r.to {
            None => holds_as(r.op, &r.value, v, Some(c.kind), self.m.units, false),
            Some(other) => {
                let to = t.columns.iter().position(|c| c.field == *other).and_then(|i| row.get(i));
                to.is_some_and(|to| !to.is_null() && holds_as(r.op, to, v, Some(c.kind), self.m.units, false))
            }
        };
        // The formats of the whole row that hold.
        let across: Vec<&ConditionalFormat> = self
            .conditional
            .iter()
            .filter(|r| r.row && elements)
            .filter(|r| t.columns.iter().zip(row).any(|(c, v)| field_of(&c.field) == r.field && holds_here(r, c, v)))
            .copied()
            .collect();
        t.columns
            .iter()
            .zip(row)
            .map(|(c, v)| {
                // A register's columns look as their one field says.
                let field = field_of(&c.field);
                let mut look = CellLook::default();
                if elements {
                    self.columns.get(field).into_iter().flatten().for_each(|o| o.over(&mut look));
                }
                across.iter().for_each(|r| r.over(&mut look));
                self.conditional
                    .iter()
                    .filter(|r| r.field == field && !(r.row && elements) && holds_here(r, c, v))
                    .for_each(|r| r.over(&mut look));
                own.iter().filter(|o| o.field.as_ref().is_none_or(|f| f == field)).for_each(|o| o.over(&mut look));
                look
            })
            .collect()
    }

    /// Row `j`'s own height on paper, mm.
    pub fn height(&self, t: &Table, j: usize) -> Option<f64> {
        self.own(t, j).iter().filter_map(|o| o.height_mm).next_back()
    }
}

/// Puts override `new` among `list`: over the one of its place, or beside it; one that says nothing takes that one out.
pub fn put(list: &mut Vec<Override>, new: Override) {
    list.retain(|o| !o.same_place(&new));
    if !new.is_plain() {
        list.push(new);
    }
}
