//! What schedules said at a time, and what changed since. [`schedule_snapshot`] keeps the tables of schedules under a name, an
//! issue's; [`schedule_compare`] holds a schedule to one, or to the same schedule of another project file. Rows are told by the
//! elements in them, by GUID, never by their place, so a schedule sorted another way has not changed.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::check::{self, MAX_LISTED, row_name};
use super::{CellLook, Column, Kind, Show, Table, cell, cells, shown_formatted, table_kept};
use crate::commands::{bad, category, flag, only, string};
use crate::engine::Session;
use crate::ids::Guid;
use crate::model::{Element, Id, MAX_TEXT, Model, Schedule};
use crate::shared::Shared;

type R = Result<Value, String>;

/// The most snapshots a project keeps, schedules in one, and cells in all of them.
pub const MAX_SNAPSHOTS: usize = 200;
const MAX_TABLES: usize = 500;
const MAX_CELLS: usize = 5_000_000;
/// The longest name of one.
const MAX_NAME: usize = 128;
/// The most pairs of rows looked at for one element in several of both tables.
const MAX_PAIRS: usize = 10_000;

/// The fill of a changed cell and of a new row, and of a cell that fails a check.
pub const CHANGED: [u8; 3] = [255, 236, 153];
pub const ADDED: [u8; 3] = [208, 238, 208];
pub const FAILS: [u8; 3] = [255, 204, 204];

/// What schedules said when it was taken.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    /// What a schedule compared with it holds, so it may be renamed.
    pub guid: Guid,
    /// The day it was taken, `YYYY-MM-DD`.
    pub taken: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    pub tables: Vec<Kept>,
}

/// One schedule as it was.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Kept {
    /// The schedule; none for one every project has, which its category tells.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule: Option<Guid>,
    pub of: String,
    pub name: String,
    pub columns: Vec<KeptColumn>,
    /// The elements of each row, and what it says under each column.
    pub rows: Vec<(Vec<Guid>, Vec<Value>)>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeptColumn {
    pub field: String,
    pub kind: Kind,
}

/// The snapshot a schedule is compared with, by its GUID. One that is gone marks nothing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Compared {
    pub with: Guid,
    /// Whether what changed is marked on sheets too.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub on_sheet: bool,
}

impl Kept {
    /// Schedule `sc`'s table `t` as it is now, without its groups' totals: they are no elements' and change with the rows they add.
    fn of(m: &Model, view: Option<Id>, sc: &Schedule, t: &Table) -> Kept {
        Kept {
            schedule: view.map(|id| m.guid(id)),
            of: category(&sc.of),
            name: sc.name.clone(),
            columns: t.columns.iter().map(|c| KeptColumn { field: c.field.clone(), kind: c.kind }).collect(),
            rows: (t.ids.iter().zip(&t.rows).enumerate())
                .filter(|(r, _)| !t.is_footer(*r))
                .map(|(_, (ids, row))| (ids.iter().map(|id| m.guid(*id)).collect(), row.clone()))
                .collect(),
        }
    }

    fn cells(&self) -> usize {
        self.rows.len() * self.columns.len()
    }

    /// Whether it is of schedule `sc`, at `view`: by its GUID, or its category where every project has it.
    fn is_of(&self, m: &Model, view: Option<Id>, sc: &Schedule) -> bool {
        match (self.schedule, view) {
            (Some(g), Some(id)) if g == m.guid(id) => true,
            // One every project has may have become the project's own since, or been so and not be now.
            (None, None) => self.of == category(&sc.of),
            (None, Some(_)) => sc.standard && self.of == category(&sc.of),
            _ => false,
        }
    }
}

impl Snapshot {
    /// What it holds of schedule `sc`, at `view`.
    pub fn table(&self, m: &Model, view: Option<Id>, sc: &Schedule) -> Option<&Kept> {
        self.tables.iter().find(|k| k.is_of(m, view, sc))
    }
}

/// What is wrong with the project's snapshots, if anything.
pub(crate) fn sound(m: &Model) -> Result<(), String> {
    if m.schedule_snapshots.is_empty() {
        return Ok(());
    }
    if m.schedule_snapshots.len() > MAX_SNAPSHOTS {
        return Err(format!("the project has {} schedule snapshots; it keeps up to {MAX_SNAPSHOTS}", m.schedule_snapshots.len()));
    }
    let mut cells = 0usize;
    for (name, s) in &m.schedule_snapshots {
        if name.trim().is_empty() || name.chars().count() > MAX_NAME {
            return Err(format!("a schedule snapshot's name is 1 to {MAX_NAME} characters, not `{name}`"));
        }
        if s.note.chars().count() > MAX_TEXT || s.taken.chars().count() > MAX_TEXT {
            return Err(format!("schedule snapshot `{name}`: its note is up to {MAX_TEXT} characters"));
        }
        if s.tables.len() > MAX_TABLES {
            return Err(format!("schedule snapshot `{name}` holds {} schedules; one holds up to {MAX_TABLES}", s.tables.len()));
        }
        cells = cells.saturating_add(s.tables.iter().map(Kept::cells).sum());
    }
    if cells > MAX_CELLS {
        return Err(format!(
            "the project's schedule snapshots hold {cells} cells, more than {MAX_CELLS}: delete one that is no longer needed"
        ));
    }
    Ok(())
}

/// How a row of a schedule stands to what it was.
#[derive(Clone, Debug, PartialEq)]
pub enum Stand {
    /// It says the same.
    Same,
    /// It was not there.
    Added,
    /// What it said under each column that says another thing now, by the column.
    Changed(Vec<(usize, Value)>),
}

/// What changed from one table to another.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Comparison {
    /// Each row of the later table, in order; a group's totals always say the same.
    pub rows: Vec<Stand>,
    /// The rows of the earlier one that are no more.
    pub removed: Vec<usize>,
    pub columns_added: Vec<String>,
    pub columns_removed: Vec<String>,
}

/// Whether two values read the same in column `c`: a length off by less than the schedule shows has not changed.
fn alike(m: &Model, kind: Kind, c: Option<&Column>, a: &Value, b: &Value) -> bool {
    if a == b || (cell(a).trim().is_empty() && cell(b).trim().is_empty()) {
        return true;
    }
    if !(a.is_number() && b.is_number()) {
        return false;
    }
    let show = || Show {
        units: m.units,
        display: &m.display,
        decimals: m.decimals,
        show_units: true,
        signs: m.signs.clone(),
        rounding: m.rounding,
    };
    let said = |v: &Value| shown_formatted(show(), kind, c.and_then(|c| c.format.as_ref()), v);
    said(a) == said(b)
}

/// The rows of `new` and of `old` that are one, each of `new`'s with its of `old`'s.
fn paired(old: &Kept, new: &Kept, shared: &[(usize, usize, Kind)]) -> Vec<Option<usize>> {
    let mut to: Vec<Option<usize>> = vec![None; new.rows.len()];
    let mut taken = vec![false; old.rows.len()];
    let mut by: HashMap<Guid, Vec<usize>> = HashMap::new();
    for (r, (guids, _)) in old.rows.iter().enumerate() {
        for g in guids {
            by.entry(*g).or_default().push(r);
        }
    }
    let mut mine: HashMap<Guid, usize> = HashMap::new();
    for g in new.rows.iter().flat_map(|(g, _)| g) {
        *mine.entry(*g).or_default() += 1;
    }
    // Which rows have elements in common, and how many.
    let mut common: HashMap<(usize, usize), usize> = HashMap::new();
    for (r, (guids, _)) in new.rows.iter().enumerate() {
        for g in guids {
            let there = by.get(g).map_or(&[][..], Vec::as_slice);
            if there.len() * mine.get(g).copied().unwrap_or(0) <= MAX_PAIRS {
                for o in there {
                    *common.entry((r, *o)).or_default() += 1;
                }
            }
        }
    }
    let text = |kind: Kind| kind.worded() || kind == Kind::YesNo;
    let same = |r: usize, o: usize, all: bool| -> usize {
        let (Some((_, a)), Some((_, b))) = (new.rows.get(r), old.rows.get(o)) else { return 0 };
        shared.iter().filter(|(i, j, kind)| (all || text(*kind)) && a.get(*i) == b.get(*j)).count()
    };
    // The likest first: what they say in words, then how many elements they share, then what they say in numbers.
    let mut pairs: Vec<(usize, usize, usize, usize, usize)> =
        common.into_iter().map(|((r, o), n)| (same(r, o, false), n, same(r, o, true), r, o)).collect();
    pairs.sort_unstable_by(|a, b| (b.0, b.1, b.2).cmp(&(a.0, a.1, a.2)).then((a.3, a.4).cmp(&(b.3, b.4))));
    let mut join = |to: &mut Vec<Option<usize>>, r: usize, o: usize| {
        if let (Some(at @ None), Some(free @ false)) = (to.get_mut(r), taken.get_mut(o)) {
            (*at, *free) = (Some(o), true);
        }
    };
    for (.., r, o) in pairs {
        join(&mut to, r, o);
    }
    // A row of several elements all made anew is the row that says the same.
    let words = |row: &[Value], new: bool| -> String {
        let at = shared.iter().filter(|x| text(x.2)).map(|(i, j, _)| if new { *i } else { *j });
        at.map(|i| row.get(i).map(cell).unwrap_or_default()).collect::<Vec<_>>().join("\u{1}")
    };
    let mut left: HashMap<String, Vec<usize>> = HashMap::new();
    for (o, (_, row)) in old.rows.iter().enumerate().rev().filter(|(_, (g, _))| g.len() > 1) {
        left.entry(words(row, false)).or_default().push(o);
    }
    for (r, (guids, row)) in new.rows.iter().enumerate() {
        if guids.len() > 1 && to.get(r) == Some(&None) {
            while let Some(o) = left.get_mut(&words(row, true)).and_then(Vec::pop) {
                join(&mut to, r, o);
                if to.get(r) != Some(&None) {
                    break;
                }
            }
        }
    }
    to
}

/// What changed from `old` to `new`; `columns` are `new`'s in the schedule, which say how its values read.
fn compared(m: &Model, old: &Kept, new: &Kept, columns: &[Column]) -> Comparison {
    let at = |of: &Kept, field: &str| of.columns.iter().position(|c| c.field == field);
    let shared: Vec<(usize, usize, Kind)> =
        new.columns.iter().enumerate().filter_map(|(i, c)| Some((i, at(old, &c.field)?, c.kind))).collect();
    let missing = |of: &Kept, from: &Kept| -> Vec<String> {
        of.columns.iter().filter(|c| at(from, &c.field).is_none()).map(|c| c.field.clone()).collect()
    };
    let to = paired(old, new, &shared);
    let stand = |r: usize, o: Option<usize>| {
        let (Some(was), Some((_, now))) = (o.and_then(|o| old.rows.get(o)), new.rows.get(r)) else { return Stand::Added };
        let changed: Vec<(usize, Value)> = shared
            .iter()
            .filter_map(|(i, j, kind)| {
                let (a, b) = (was.1.get(*j).unwrap_or(&Value::Null), now.get(*i).unwrap_or(&Value::Null));
                (!alike(m, *kind, columns.get(*i), a, b)).then(|| (*i, a.clone()))
            })
            .collect();
        if changed.is_empty() { Stand::Same } else { Stand::Changed(changed) }
    };
    let there: BTreeSet<usize> = to.iter().copied().flatten().collect();
    Comparison {
        rows: to.iter().enumerate().map(|(r, o)| stand(r, *o)).collect(),
        removed: (0..old.rows.len()).filter(|o| !there.contains(o)).collect(),
        columns_added: missing(new, old),
        columns_removed: missing(old, new),
    }
}

/// The snapshot schedule `sc` is compared with, and its name.
pub fn of_schedule<'a>(m: &'a Model, sc: &Schedule) -> Option<(&'a str, &'a Snapshot)> {
    let with = sc.compared.as_ref()?.with;
    m.schedule_snapshots.iter().find(|(_, s)| s.guid == with).map(|(n, s)| (n.as_str(), &**s))
}

/// What changed in `table`, that of schedule `sc` at `view`, since the snapshot it is compared with; none where it is with none,
/// or with one taken before the schedule was made.
pub fn since(m: &Model, view: Option<Id>, sc: &Schedule, table: &Table) -> Option<Comparison> {
    let (_, s) = of_schedule(m, sc)?;
    let mut found = compared(m, s.table(m, view, sc)?, &Kept::of(m, view, sc, table), &table.columns);
    if !table.footers.is_empty() {
        let mut stands = std::mem::take(&mut found.rows).into_iter();
        let stand = |r| if table.is_footer(r) { Some(Stand::Same) } else { stands.next() };
        found.rows = (0..table.rows.len()).map_while(stand).collect();
    }
    Some(found)
}

/// How each row of `table`, on a sheet, stands to the snapshot. One that lists only what its sheet's plans show is a part of what was
/// kept: its rows stand as those of the same elements in the whole schedule.
fn stands(m: &Model, view: Option<Id>, sc: &Schedule, table: &Table) -> Option<Vec<Stand>> {
    if !sc.visible_in.as_ref().is_some_and(super::VisibleIn::is_sheet) {
        return Some(since(m, view, sc, table)?.rows);
    }
    let whole = table_kept(m, view, sc).ok()?;
    let found = since(m, view, sc, &whole)?.rows;
    let mut at: HashMap<Id, usize> = HashMap::new();
    for (r, id) in whole.ids.iter().enumerate().filter_map(|(r, ids)| Some((r, *ids.first()?))) {
        at.entry(id).or_insert(r);
    }
    // Grouped, a row's first element here may be another of the whole one's.
    for (r, id) in whole.ids.iter().enumerate().flat_map(|(r, ids)| ids.iter().skip(1).map(move |id| (r, *id))) {
        at.entry(id).or_insert(r);
    }
    let of = |ids: &Vec<Id>| ids.first().and_then(|id| at.get(id)).and_then(|r| found.get(*r)).cloned().unwrap_or(Stand::Same);
    Some(table.ids.iter().map(of).collect())
}

/// Fills the cells of `looks`, those of `table` on a sheet, that schedule `sc` marks there: what changed, and what fails a check.
pub(crate) fn mark(m: &Model, view: Option<Id>, sc: &Schedule, table: &Table, looks: &mut [Vec<CellLook>]) {
    if sc.compared.as_ref().is_some_and(|c| c.on_sheet)
        && let Some(stands) = stands(m, view, sc, table)
    {
        for (row, stand) in looks.iter_mut().zip(&stands) {
            match stand {
                Stand::Same => {}
                Stand::Added => row.iter_mut().for_each(|l| l.background = Some(ADDED)),
                Stand::Changed(cells) => {
                    for (i, _) in cells {
                        if let Some(l) = row.get_mut(*i) {
                            l.background = Some(CHANGED);
                        }
                    }
                }
            }
        }
    }
    if sc.checks_on_sheet {
        for p in check::problems(m, view, sc, table).unwrap_or_default() {
            if let Some(l) = p.column.and_then(|i| looks.get_mut(p.row)?.get_mut(i)) {
                l.background = Some(FAILS);
            }
        }
    }
}

/// A name of a snapshot `key` gives, trimmed.
fn name_in(c: &str, p: &Value, key: &str) -> Result<Option<String>, String> {
    match string(c, p, key)?.map(|n| n.trim().to_string()) {
        Some(n) if n.is_empty() || n.chars().count() > MAX_NAME => Err(bad(c, format!("`{key}` is 1 to {MAX_NAME} characters"))),
        n => Ok(n),
    }
}

fn found<'a>(c: &str, m: &'a Model, name: &str) -> Result<&'a Snapshot, String> {
    let there = || m.schedule_snapshots.keys().map(String::as_str).collect::<Vec<_>>().join(", ");
    m.schedule_snapshots.get(name).map(|s| &**s).ok_or_else(|| bad(c, format!("there's no snapshot `{name}` (there are: {})", there())))
}

pub(crate) fn schedule_snapshot(s: &mut Session, p: &Value) -> R {
    let c = "schedule_snapshot";
    only(c, p, &["name", "schedules", "note", "replace", "rename", "delete"])?;
    let Some(name) = name_in(c, p, "name")? else {
        let list: Vec<Value> = s.model.schedule_snapshots.iter().map(|(n, s)| listed(n, s)).collect();
        return Ok(json!({"snapshots": list}));
    };
    if flag(c, p, "delete")? {
        let gone = found(c, &s.model, &name)?.guid;
        let m = s.model_mut();
        m.schedule_snapshots.remove(&name);
        let of = |e: &Element| matches!(e, Element::Schedule(sc) if sc.compared.as_ref().is_some_and(|x| x.with == gone));
        let ids: Vec<Id> = m.elements.iter().filter(|(_, e)| of(e)).map(|(id, _)| *id).collect();
        for id in ids {
            if let Some(Element::Schedule(sc)) = m.elements.get_mut(id) {
                sc.compared = None;
            }
        }
        return Ok(json!({"deleted": name}));
    }
    if let Some(to) = name_in(c, p, "rename")? {
        found(c, &s.model, &name)?;
        if to != name && s.model.schedule_snapshots.contains_key(&to) {
            return Err(bad(c, format!("there's already a snapshot `{to}`")));
        }
        let m = s.model_mut();
        if let Some(x) = m.schedule_snapshots.remove(&name) {
            m.schedule_snapshots.insert(to.clone(), x);
        }
        return Ok(json!({"name": to}));
    }
    let m = &*s.model;
    let was = m.schedule_snapshots.get(&name).map(|x| x.guid);
    if was.is_some() && !flag(c, p, "replace")? {
        return Err(bad(c, format!("there's already a snapshot `{name}`: name it another way, or give `replace`")));
    }
    let asked: Vec<Value> = match p.get("schedules") {
        None | Some(Value::Null) => m.elements.iter().filter(|(_, e)| matches!(e, Element::Schedule(_))).map(|(id, _)| json!(id)).collect(),
        Some(Value::Array(list)) => list.clone(),
        Some(v) => vec![v.clone()],
    };
    if asked.is_empty() {
        return Err(bad(c, "the project has no schedule of its own; say which `schedules` to keep"));
    }
    if asked.len() > MAX_TABLES {
        return Err(bad(c, format!("a snapshot holds up to {MAX_TABLES} schedules")));
    }
    let mut tables: Vec<Kept> = Vec::new();
    for v in &asked {
        let (view, sc) = cells::find_schedule(m, v).ok_or_else(|| bad(c, format!("there's no schedule {v}")))?;
        let t = table_kept(m, view, &sc).map_err(|e| bad(c, e))?;
        if !tables.iter().any(|k| k.is_of(m, view, &sc)) {
            tables.push(Kept::of(m, view, &sc, &t));
        }
    }
    let note = string(c, p, "note")?.unwrap_or_default().trim().to_string();
    let taken = crate::parameters::today();
    let snapshot = Snapshot { guid: was.unwrap_or_else(|| m.elements.fresh()), taken, note, tables };
    let reply = listed(&name, &snapshot);
    s.model_mut().schedule_snapshots.insert(name, Shared::new(snapshot));
    sound(&s.model).map_err(|e| bad(c, e))?;
    Ok(reply)
}

fn listed(name: &str, s: &Snapshot) -> Value {
    let of: Vec<Value> = s.tables.iter().map(|t| json!({"schedule": t.name, "rows": t.rows.len()})).collect();
    json!({"name": name, "guid": s.guid, "taken": s.taken, "note": s.note, "schedules": of})
}

pub(crate) fn schedule_compare(s: &mut Session, p: &Value) -> R {
    let c = "schedule_compare";
    only(c, p, &["schedule", "snapshot", "path", "to", "mark"])?;
    let (mut view, mut sc) = cells::named_in(c, &s.model, p)?;
    let (from, path, to) = (name_in(c, p, "snapshot")?, string(c, p, "path")?, name_in(c, p, "to")?);
    let mark = string(c, p, "mark")?;
    if from.is_some() && path.is_some() {
        return Err(bad(c, "give `snapshot` or `path`, not both"));
    }
    match (mark.as_deref(), &from) {
        (None, _) => {}
        (Some("none"), _) => {
            if sc.compared.take().is_some() {
                view = Some(check::kept_as(c, s, view, &sc)?);
            }
            if from.is_none() && path.is_none() {
                return Ok(json!({"schedule": sc.name, "mark": "none"}));
            }
        }
        (Some(how @ ("screen" | "sheet")), Some(name)) => {
            sc.compared = Some(Compared { with: found(c, &s.model, name)?.guid, on_sheet: how == "sheet" });
            view = Some(check::kept_as(c, s, view, &sc)?);
        }
        (Some("screen" | "sheet"), None) => return Err(bad(c, "only what changed since a `snapshot` is marked")),
        (Some(how), _) => return Err(bad(c, format!("`mark` is none, screen or sheet, not `{how}`"))),
    }
    let m = &*s.model;
    let table = table_kept(m, view, &sc).map_err(|e| bad(c, e))?;
    let held = |name: &str| -> Result<Kept, String> {
        let of = found(c, m, name)?.table(m, view, &sc).cloned();
        of.ok_or_else(|| bad(c, format!("snapshot `{name}` doesn't hold the schedule `{}`", sc.name)))
    };
    let (old, from) = match (&from, path) {
        (Some(name), _) => (held(name)?, name.clone()),
        (None, Some(path)) => (of_file(c, m, view, &sc, &path)?, path),
        (None, None) => return Err(bad(c, "give the `snapshot` to compare with, or the `path` of a project file")),
    };
    let (new, to) = match to {
        Some(name) => (held(&name)?, json!(name)),
        None => (Kept::of(m, view, &sc, &table), Value::Null),
    };
    // Its columns as the schedule shows them, where what is compared is not the schedule as it is.
    let columns: Vec<Column> = if to.is_null() { table.columns.clone() } else { Vec::new() };
    Ok(told(&compared(m, &old, &new, &columns), &old, &new, json!({"schedule": sc.name, "from": from, "to": to})))
}

/// The schedule in the project file at `path` that is `sc`: by its GUID, by its name, or by the category every project has it of.
fn of_file(c: &str, m: &Model, view: Option<Id>, sc: &Schedule, path: &str) -> Result<Kept, String> {
    let other = crate::commands::read_project(&PathBuf::from(path), None).map_err(|e| bad(c, e))?;
    let at = view.and_then(|id| other.elements.id(m.guid(id))).and_then(|id| match other.elements.get(id) {
        Some(Element::Schedule(theirs)) => Some((Some(id), theirs.clone())),
        _ => None,
    });
    let of = category(&sc.of);
    let there = at
        .or_else(|| cells::find_schedule(&other, &json!(sc.name)))
        .or_else(|| (view.is_none() || sc.standard).then(|| cells::find_schedule(&other, &json!(of))).flatten())
        .filter(|(_, theirs)| category(&theirs.of) == of);
    let (theirs, schedule) = there.ok_or_else(|| bad(c, format!("{path} has no schedule `{}`", sc.name)))?;
    let t = table_kept(&other, theirs, &schedule).map_err(|e| bad(c, e))?;
    Ok(Kept::of(&other, theirs, &schedule, &t))
}

/// `found` as the command answers it, added to `out`.
fn told(found: &Comparison, old: &Kept, new: &Kept, mut out: Value) -> Value {
    let row = |of: &Kept, r: usize| {
        let (guids, cells) = of.rows.get(r).map_or((&[][..], &[][..]), |(g, c)| (g.as_slice(), c.as_slice()));
        json!({"row": row_name(cells), "elements": guids})
    };
    let (mut added, mut changed) = (Vec::new(), Vec::new());
    let mut counts: BTreeMap<&str, usize> = [("added", 0), ("removed", found.removed.len()), ("changed", 0), ("unchanged", 0)].into();
    for (r, stand) in found.rows.iter().enumerate() {
        let what = match stand {
            Stand::Same => "unchanged",
            Stand::Added => {
                if added.len() < MAX_LISTED {
                    added.push(row(new, r));
                }
                "added"
            }
            Stand::Changed(cells) => {
                // It is called what it was, so that what it is called now doesn't hide which one it is.
                let mut before = new.rows.get(r).map(|(_, c)| c.clone()).unwrap_or_default();
                for (i, was) in cells {
                    if let Some(c) = before.get_mut(*i) {
                        *c = was.clone();
                    }
                }
                let name = row_name(&before);
                for (i, was) in cells {
                    if changed.len() < MAX_LISTED
                        && let Some(column) = new.columns.get(*i)
                    {
                        let mut line = row(new, r);
                        line["row"] = json!(name);
                        line["field"] = json!(column.field);
                        line["kind"] = json!(column.kind);
                        line["was"] = was.clone();
                        line["now"] = new.rows.get(r).and_then(|(_, c)| c.get(*i)).cloned().unwrap_or(Value::Null);
                        changed.push(line);
                    }
                }
                "changed"
            }
        };
        *counts.entry(what).or_default() += 1;
    }
    out["counts"] = json!(counts);
    out["added"] = json!(added);
    out["removed"] = found.removed.iter().take(MAX_LISTED).map(|r| row(old, *r)).collect();
    out["changed"] = json!(changed);
    out["columns_added"] = json!(found.columns_added);
    out["columns_removed"] = json!(found.columns_removed);
    out
}
