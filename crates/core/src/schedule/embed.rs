//! A schedule within another ([`crate::model::Schedule::embed`], Revit's embedded schedule): under each room, level or wall, the
//! elements of another category that stand in it, with fields of their own in the outer one's columns.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::groups::{Band, Within};
use super::{Column, Field, Filter, MAX_FIELDS, Show, Sort, Table, affixed, shown_formatted};
use crate::commands::{Parts, category, element_facts_of};
use crate::model::{Element, Guid, Id, Model, Schedule};
use crate::rooms::Rooms;

/// The categories a schedule may stand in, and what an element says of its own of each.
const OUTER: [(&str, &str); 3] = [("room", "room"), ("level", "level"), ("wall", "host")];

/// The schedule within.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Embed {
    /// The category of its rows.
    pub of: String,
    /// Its fields, each in one of the outer schedule's columns, from the second.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<Field>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub filters: Vec<Filter>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sort: Vec<Sort>,
    /// Its headings left out.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_headings: bool,
}

impl Embed {
    /// It as a schedule of its own.
    pub(super) fn schedule(&self, outer: &Schedule) -> Schedule {
        let strip = |s: &Sort| Sort { header: false, footer: false, blank: false, count: false, untitled: false, ..s.clone() };
        Schedule {
            name: outer.name.clone(),
            of: self.of.clone(),
            fields: self.fields.clone(),
            filters: self.filters.clone(),
            sort: self.sort.iter().map(strip).collect(),
            no_grand_total: true,
            phase: outer.phase.clone(),
            phase_filter: outer.phase_filter.clone(),
            options: outer.options.clone(),
            ..Schedule::default()
        }
    }
}

/// The categories a schedule within one of `outer`s may be of: those that say which of them they stand in.
pub fn categories(outer: &str) -> Vec<&'static str> {
    match outer {
        "room" | "wall" => vec!["component", "door", "window"],
        "level" => {
            super::filtered().into_iter().filter(|c| !matches!(*c, "level" | "sheet" | "keynote" | "revision" | "revisioncloud")).collect()
        }
        _ => Vec::new(),
    }
}

/// What is wrong with the schedule within `sc`.
pub(super) fn check(m: &Model, sc: &Schedule, columns: usize) -> Result<(), String> {
    let Some(embed) = &sc.embed else { return Ok(()) };
    let (outer, inner) = (sc.category(), category(&embed.of));
    if !OUTER.iter().any(|(c, _)| *c == outer) {
        return Err(format!("a schedule of {outer}s holds none within; one of rooms, levels or walls does"));
    }
    if !categories(&outer).contains(&inner.as_str()) {
        return Err(format!("a schedule of {inner}s can't stand within one of {outer}s: they don't say which is theirs"));
    }
    if embed.fields.len() > MAX_FIELDS {
        return Err(format!("the schedule within has {} fields; up to {MAX_FIELDS}", embed.fields.len()));
    }
    let shown = match embed.fields.is_empty() {
        true => super::defaults(&inner).len(),
        false => embed.fields.iter().filter(|f| !f.hidden).count(),
    };
    if shown + 1 > columns {
        return Err(format!(
            "the schedule within shows {shown} fields, from the second of its {columns} columns: show fewer, or add columns"
        ));
    }
    super::check(m, &embed.schedule(sc)).map_err(|e| format!("the schedule within: {e}"))
}

/// The outer element each of `ids` stands in, as `key` of its JSON says; the rooms at both sides of an opening.
fn within(m: &Model, ids: &[Id], key: &str) -> BTreeMap<Id, Vec<Id>> {
    let rooms = Rooms::new(m);
    let mut out: BTreeMap<Id, Vec<Id>> = BTreeMap::new();
    for &id in ids {
        let Some(e) = m.elements.get(id) else { continue };
        let of: Vec<Id> = match e {
            Element::Door(o) | Element::Window(o) if key == "room" => {
                [true, false].into_iter().filter_map(|to| super::belongs::beside(m, &rooms, o, to)).collect()
            }
            _ => {
                let json = element_facts_of(m, id, &rooms, Parts { told: false, quantities: false, finishes: false, shape: false });
                let at = |k: &str| json.get(k).and_then(|g| serde_json::from_value::<Guid>(g.clone()).ok()).and_then(|g| m.elements.id(g));
                at(key).or_else(|| (key == "host").then(|| at("host_element")).flatten()).into_iter().collect()
            }
        };
        for o in of {
            let list = out.entry(o).or_default();
            if list.last() != Some(&id) {
                list.push(id);
            }
        }
    }
    out
}

/// Puts the rows of the schedule within `sc` under the rows of `t` whose elements they stand in: bands of `t`, none of its rows.
pub(super) fn lay(m: &Model, sc: &Schedule, t: &mut Table) -> Result<(), String> {
    let Some(embed) = &sc.embed else { return Ok(()) };
    let outer = sc.category();
    let Some((_, key)) = OUTER.iter().find(|(c, _)| *c == outer) else { return Ok(()) };
    let inner_sc = embed.schedule(sc);
    let inner = super::table(m, &inner_sc)?;
    // Each inner row, by the element it is of.
    let ids: Vec<Id> = inner.ids.iter().filter_map(|ids| ids.first().copied()).collect();
    let row_of: BTreeMap<Id, usize> = inner.ids.iter().enumerate().filter_map(|(j, ids)| Some((*ids.first()?, j))).collect();
    let within = within(m, &ids, key);
    let width = t.columns.len();
    // Its values as read, since the outer column holds something else.
    let line = |row: usize, heading: bool, of: Vec<Id>, texts: &mut dyn Iterator<Item = String>| -> Band {
        let mut cells = vec![Value::Null];
        cells.extend(texts.take(width.saturating_sub(1)).map(|s| if s.is_empty() { Value::Null } else { Value::String(s) }));
        cells.resize(width, Value::Null);
        Band { before: row + 1, from: row, within: Some(Within { heading, of }), cells, ..Band::default() }
    };
    let show =
        Show { units: m.units, display: &m.display, decimals: m.decimals, show_units: false, signs: m.signs.clone(), rounding: m.rounding };
    let said = |c: &Column, v: &Value| {
        let text = affixed(c.prefix.as_deref(), c.suffix.as_deref(), shown_formatted(show.clone(), c.kind, c.format.as_ref(), v));
        if v.is_boolean() { m.language.word(&text).to_string() } else { text }
    };
    let heading = |c: &Column| {
        let column = Column { heading: super::belongs::said(&c.heading, |w| m.language.word(w).to_string()), ..c.clone() };
        super::heading_shown(m.units, &m.display, super::unit_show(&m.display, false, c.kind, c.format.as_ref()), c.heading_case, &column)
    };
    let mut lines = Vec::new();
    for (r, of) in t.ids.iter().enumerate() {
        let mut stand: Vec<usize> = of.iter().filter_map(|o| within.get(o)).flatten().filter_map(|id| row_of.get(id).copied()).collect();
        stand.sort_unstable();
        stand.dedup();
        if !stand.is_empty() && !embed.no_headings {
            lines.push(line(r, true, Vec::new(), &mut inner.columns.iter().map(heading)));
        }
        for j in stand {
            let (Some(cells), Some(ids)) = (inner.rows.get(j), inner.ids.get(j)) else { continue };
            lines.push(line(r, false, ids.clone(), &mut inner.columns.iter().zip(cells).map(|(c, v)| said(c, v))));
        }
    }
    // Before the footers and headings that stand at the same place, which are of the groups round their row.
    let own = std::mem::take(&mut t.bands);
    t.bands = lines;
    t.bands.extend(own);
    t.bands.sort_by_key(|b| b.before);
    Ok(())
}
