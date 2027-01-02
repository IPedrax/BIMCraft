//! A schedule's rows, kept between edits: after one, only the rows it reaches ([`super::depends`]) are made again and put
//! back in their order; the rest are the ones made before. They are kept for each schedule by the state of the project they
//! were made from, shared by the model's copies ([`crate::derived::Derived`]), so an undo is one more edit and not a table
//! made from nothing. The table made whole ([`super::table`]) is the oracle: in tests every kept table is held to it.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex};

use rayon::prelude::*;
use serde_json::Value;

use super::belongs::{Above, Belongs};
use super::depends::{self, Reach};
use super::matching::Match;
use super::reckon::FormulaUnits;
use super::{
    Calculate, Field, FieldFormat, Filter, Kind, MULTI, Op, Reckoning, Row, Table, TableKey, alike, keeps, listed, sorts_as, sources,
};
use crate::classification::keynotes::KEYNOTE;
use crate::commands::{Parts, category, element_facts_of};
use crate::model::{Element, Id, Model, Schedule};
use crate::rooms::Rooms;

/// What a value sorts and groups by: numbers (and numeric text such as marks "2" and "10") by value first, then other text,
/// in any case first, the numbers in it by value too (`Stair 2` before `Stair 10`).
#[derive(Clone, Debug)]
pub(super) struct Key {
    /// Its place among the values its sort field puts first.
    pub(super) first: Option<usize>,
    number: Option<f64>,
    lower: String,
    /// What the row says of it.
    pub(super) text: String,
}

impl Key {
    pub(super) fn of(v: &Value) -> Key {
        let text = super::cell(v);
        let number = text.trim().parse::<f64>().ok();
        Key { first: None, number, lower: if number.is_some() { String::new() } else { text.to_lowercase() }, text }
    }

    pub(super) fn order(&self, other: &Key) -> Ordering {
        self.leads(other).then_with(|| self.by_value(other))
    }

    /// Those its sort field puts first, in its order, before the rest.
    fn leads(&self, other: &Key) -> Ordering {
        match (self.first, other.first) {
            (Some(a), Some(b)) => a.cmp(&b),
            (a, b) => b.is_some().cmp(&a.is_some()),
        }
    }

    fn by_value(&self, other: &Key) -> Ordering {
        match (self.number, other.number) {
            (Some(x), Some(y)) => x.total_cmp(&y),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => by_numbers(&self.lower, &other.lower).then_with(|| self.text.cmp(&other.text)),
        }
    }
}

/// Two texts letter by letter, with each number in them by value, however long: `D-2`, `D-2b`, `D-3`, `D-10`.
fn by_numbers(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a, b);
    loop {
        let ((x, after_x), (y, after_y)) = (number_first(a), number_first(b));
        if !x.is_empty() && !y.is_empty() {
            let (p, q) = (x.trim_start_matches('0'), y.trim_start_matches('0'));
            match p.len().cmp(&q.len()).then_with(|| p.cmp(q)) {
                Ordering::Equal => (a, b) = (after_x, after_y),
                unlike => return unlike,
            }
            continue;
        }
        let (mut rest_a, mut rest_b) = (a.chars(), b.chars());
        match (rest_a.next(), rest_b.next()) {
            (None, None) => return Ordering::Equal,
            (p, q) if p == q => (a, b) = (rest_a.as_str(), rest_b.as_str()),
            (p, q) => return p.cmp(&q),
        }
    }
}

/// The digits `text` starts with, and what follows them.
fn number_first(text: &str) -> (&str, &str) {
    text.split_at(text.bytes().take_while(u8::is_ascii_digit).count())
}

/// A row made: its element, its cells (one for each field, hidden ones too), and what it sorts by.
#[derive(Debug)]
pub(super) struct Made {
    pub(super) id: Id,
    /// The other elements it lists: the windows of its unit, where a schedule has one row for windows joined into one. None in a row kept.
    pub(super) with: Vec<Id>,
    pub(super) cells: Vec<Value>,
    pub(super) keys: Vec<Key>,
    /// Its sort fields' values as its groups say them ([`super::groups`]); none where no group says one.
    pub(super) heads: Vec<Value>,
}

impl Made {
    /// The elements it lists.
    pub(super) fn ids(&self) -> impl Iterator<Item = Id> + '_ {
        std::iter::once(self.id).chain(self.with.iter().copied())
    }

    /// Whether the two come together where rows are grouped.
    pub(super) fn groups_with(&self, other: &Made) -> bool {
        self.keys.iter().zip(&other.keys).all(|(a, b)| a.order(b) == Ordering::Equal)
    }
}

/// What makes the rows of one schedule of one model.
pub(super) struct Maker<'a> {
    pub(super) m: &'a Model,
    pub(super) sc: &'a Schedule,
    /// The sheet it is on, which a schedule of revisions lists those of.
    pub(super) on: Option<Id>,
    pub(super) cat: &'a str,
    pub(super) fields: &'a [Field],
    /// Its formulas, what its category's fields hold, and the numbers it calculates with.
    pub(super) by: &'a Reckoning<'a>,
    /// Its sort fields, each with whether it runs down.
    pub(super) sort: &'a [(&'a str, bool)],
    /// The link each element that is not the project's own comes from, by its name.
    pub(super) links: Option<&'a BTreeMap<Id, String>>,
}

/// Whether each row of a schedule of `cat` is one element's.
fn plain(cat: &str) -> bool {
    !matches!(
        cat,
        "curtainpanel"
            | "mullion"
            | "fascia"
            | "gutter"
            | "wallsweep"
            | "framingmember"
            | "planting"
            | "irrigationzone"
            | "massfloor"
            | "stairstorey"
            | "view"
            | "materiallayer"
            | KEYNOTE
            | crate::revisions::LIST
    )
}

/// The elements `sc` of `cat` has rows of, in order of id, before its filters: those a row is of a part of too.
pub(super) fn stand_for(m: &Model, sc: &Schedule, cat: &str) -> Vec<Id> {
    if !plain(cat) {
        return sources(m, cat, None).into_iter().map(|(id, ..)| id).collect();
    }
    if cat == MULTI {
        let cats = listed(sc);
        let cats: BTreeSet<&str> = cats.iter().map(String::as_str).collect();
        return m.elements.iter().filter(|(_, e)| cats.iter().any(|c| m.filed_under(e, c))).map(|(id, _)| *id).collect();
    }
    m.elements.iter().filter(|(_, e)| stands(m, sc, e, cat)).map(|(id, _)| *id).collect()
}

/// Whether `sc` of category `cat` has a row of element `e`, before its filters. An excluded part has none, but where the schedule
/// filters by it.
fn stands(m: &Model, sc: &Schedule, e: &Element, cat: &str) -> bool {
    let left_out = matches!(e, Element::Part(p) if p.excluded) && !sc.filters.iter().any(|f| f.field == "Excluded");
    m.filed_under(e, cat) && in_list(m, e) && !left_out
}

/// Whether a schedule of its category lists `e`: a sheet may be kept out of the sheet list, and a cloud of another revision system
/// than the current one isn't listed.
fn in_list(m: &Model, e: &Element) -> bool {
    match e {
        Element::Sheet(s) => !s.unlisted,
        Element::DetailLine(l) => l.cloud.is_none() || m.cloud_is_current(l),
        Element::RevisionCloud(c) => m.revision(c.revision).is_some_and(|(_, r)| m.is_current(r)),
        _ => true,
    }
}

/// How many elements' rows a core makes at a time; fewer than this are made on one.
const SPREAD: usize = 256;

impl Maker<'_> {
    /// Whether each of its rows is one element's, read from its JSON ([`element_facts_of`]).
    fn plain(&self) -> bool {
        plain(self.cat)
    }

    /// Every field it reads: its columns', its filters' and its sort's, and those its formulas read.
    fn names(&self) -> BTreeSet<String> {
        let read = self.by.formulas.values().flat_map(|f| super::formula::names(f.text).unwrap_or_default());
        let own = self
            .fields
            .iter()
            .filter(|f| !f.of_row)
            .map(|f| f.name.clone())
            .chain(self.sc.filters.iter().flat_map(|f| std::iter::once(&f.field).chain(&f.to).cloned()));
        let sorted = self.sort.iter().map(|(n, _)| n.to_string());
        own.chain(sorted).chain(read).filter(|n| !self.by.formulas.contains_key(n.as_str())).collect()
    }

    /// Whether its rows keep what they share with those they are grouped with: a heading says it, and a grouped row is known by it.
    fn headed(&self) -> bool {
        self.sc.grouped || super::groups::any(&self.sc.sort)
    }

    pub(super) fn kind(&self, name: &str) -> Option<Kind> {
        self.by.formulas.get(name).map(|f| f.kind).or_else(|| self.by.kinds.get(name).copied())
    }

    /// Element `e`'s row, unless a filter leaves it out.
    fn row(&self, id: Id, e: &Element, mut json: Value, belongs: &dyn Above) -> Option<Made> {
        if let (Some(link), Some(o)) = (self.links.and_then(|l| l.get(&id)), json.as_object_mut()) {
            o.insert("link".into(), Value::String(link.clone()));
        }
        let mut row = Row { m: self.m, e, cat: self.cat, json, by: self.by, belongs, done: BTreeMap::new() };
        if !self.sc.matching.keeps(&self.sc.filters, |f| {
            let (v, kind) = (row.get(&f.field), self.kind(&f.field));
            match f.to.as_ref().map(|to| row.get(to)) {
                // With nothing to compare it with, it differs.
                Some(Value::Null) => matches!(f.op, Op::NotEquals | Op::NotContains | Op::NotBeginsWith | Op::NotEndsWith),
                Some(value) => super::holds_as(f.op, &value, &v, kind, self.m.units, f.match_case),
                None => keeps(f, &v, kind, self.m.units),
            }
        }) {
            return None;
        }
        let mut cells: Vec<Value> = self.fields.iter().map(|f| if f.of_row { Value::Null } else { row.get(&f.name) }).collect();
        // An area with no loop round it says so, and so does each total it would be in. A second area in a loop counts nothing.
        if matches!(e, Element::Area(_)) && row.json.get("shares_loop_with").is_none() {
            for (f, v) in self.fields.iter().zip(&mut cells) {
                if v.is_null() && super::of_area(self.cat, f) {
                    *v = Value::String(crate::areas::open_word(self.m));
                }
            }
        }
        let key = |(i, (n, _)): (usize, &(&str, bool))| {
            let v = row.get(n);
            let first = self.sc.sort.get(i).filter(|s| s.field == *n && !s.order.is_empty()).and_then(|s| {
                let said = super::cell(&v).to_lowercase();
                s.order.iter().position(|o| o.to_lowercase() == said)
            });
            Key { first, ..Key::of(&alike(self.kind(n), &sorts_as(self.m, self.cat, n, v))) }
        };
        let keys = self.sort.iter().enumerate().map(key).collect();
        let heads = if self.headed() { self.sort.iter().map(|(n, _)| row.get(n)).collect() } else { Vec::new() };
        Some(Made { id, with: Vec::new(), cells, keys, heads })
    }

    /// The rows of elements `ids`, in their order, on every core where they are many.
    fn of(&self, ids: &[Id]) -> Vec<Arc<Made>> {
        let names = self.names();
        let cloud_placements = self.cat == crate::revisions::CLOUD
            && (["Sheet Number", "Sheet Name", "View Name"].iter().any(|name| names.contains(*name))
                || (self.m.revisions_by_sheet && names.contains("Revision")));
        let placements = cloud_placements.then(|| super::project_cloud_placements(self.m));
        let parts = Parts {
            told: false,
            quantities: names.iter().any(|n| super::measured(n)),
            finishes: super::of_finishes(names.iter().map(String::as_str)),
            shape: false,
        };
        let some = |ids: &[Id]| -> Vec<Arc<Made>> {
            let rooms = Rooms::new(self.m);
            let belongs = Belongs::new(self.m, &rooms);
            ids.iter()
                .filter_map(|id| Some((*id, self.m.elements.get(*id)?)))
                .flat_map(|(id, e)| {
                    let mut facts = element_facts_of(self.m, id, &rooms, parts);
                    if let (Some(placements), Element::RevisionCloud(cloud)) = (&placements, e) {
                        let on = placements.get(&id).map_or(&[][..], Vec::as_slice);
                        super::project_cloud_placement_facts(self.m, cloud, on, &mut facts);
                    }
                    let rows = if matches!(e, Element::Truss(_)) { super::trusses(self.m, id, facts) } else { vec![facts] };
                    let belongs = &belongs;
                    rows.into_iter().filter_map(move |facts| self.row(id, e, facts, belongs).map(Arc::new))
                })
                .collect()
        };
        if ids.len() < SPREAD {
            return some(ids);
        }
        // Made once for the model, before every core asks for it.
        self.m.lookup();
        ids.par_chunks(SPREAD).flat_map_iter(some).collect()
    }

    /// The elements it has rows of, in order of id, before its filters.
    fn elements(&self) -> Vec<Id> {
        stand_for(self.m, self.sc, self.cat)
    }

    /// Whether element `id` is one it has a row of, before its filters.
    fn has(&self, id: Id) -> bool {
        let Some(e) = self.m.elements.get(id) else { return false };
        if self.cat == MULTI { listed(self.sc).iter().any(|c| self.m.filed_under(e, c)) } else { stands(self.m, self.sc, e, self.cat) }
    }

    /// How row `a` stands to `b`, by its sort fields alone.
    pub(super) fn order(&self, a: &Made, b: &Made) -> Ordering {
        for ((_, down), (x, y)) in self.sort.iter().zip(a.keys.iter().zip(&b.keys)) {
            let first = x.leads(y);
            if first != Ordering::Equal {
                return first;
            }
            let o = x.by_value(y);
            if o != Ordering::Equal {
                return if *down { o.reverse() } else { o };
            }
        }
        Ordering::Equal
    }

    /// Every row, sorted; rows that sort the same, in order of their elements.
    pub(super) fn all(&self) -> Vec<Arc<Made>> {
        let mut rows = if self.plain() {
            self.of(&self.elements())
        } else {
            let rooms = Rooms::new(self.m);
            let belongs = Belongs::new(self.m, &rooms);
            let made = |(id, e, json): (Id, _, Value)| self.row(id, e, json, &belongs).map(Arc::new);
            sources(self.m, self.cat, self.on).into_iter().filter_map(made).collect()
        };
        rows.sort_by(|a, b| self.order(a, b));
        rows
    }

    /// `rows` with those of elements `ids`, which it has none of, made and put in their order.
    fn again(&self, mut rows: Vec<Arc<Made>>, ids: &[Id]) -> Vec<Arc<Made>> {
        for made in self.of(ids) {
            let at = rows.partition_point(|r| self.order(r, &made).then(r.id.cmp(&made.id)) == Ordering::Less);
            rows.insert(at, made);
        }
        rows
    }
}

/// What of a field its cells are made by: its name, its formula, what that gives and the units it was written in, and, where
/// the schedule calculates with the numbers it shows, its format.
type Defined = (String, Option<String>, Option<Kind>, Option<FormulaUnits>, Option<FieldFormat>, bool);

/// What a schedule's rows are made by: with the same, of the same model, they are the same rows.
#[derive(Clone, Debug, PartialEq)]
struct Definition {
    cat: String,
    categories: Vec<String>,
    fields: Vec<Defined>,
    calculate: Calculate,
    filters: Vec<Filter>,
    matching: Match,
    sort: Vec<(String, bool)>,
    order: Vec<Vec<String>>,
    headed: bool,
}

/// A schedule's rows, and what they were made of.
struct Kept {
    definition: Definition,
    /// The project as it was, its elements shared with it and nothing derived.
    of: Model,
    rows: Vec<Arc<Made>>,
    /// The elements whose rows read past what their fields say ([`depends::loose`]), made again after every edit; those a filter
    /// leaves out too.
    loose: BTreeSet<Id>,
    bytes: usize,
    /// How many elements' rows were made for it the last time; none where every one was.
    #[cfg(test)]
    made: Option<usize>,
}

/// The schedules' rows kept with a model's copies.
#[derive(Default)]
pub(crate) struct Store {
    kept: HashMap<TableKey, Kept>,
    settled: HashMap<TableKey, Settled>,
}

/// The table of a schedule that reads more than its elements (a material takeoff, wall sweeps, fascias, gutters, areas), and what it is of.
struct Settled {
    sc: Schedule,
    /// What it lists no more than, where that is what plans show.
    only: Option<BTreeSet<Id>>,
    of: Model,
    table: Arc<Table>,
}

/// The most cells of a table kept whole ([`Settled`]).
const CELLS: usize = 500_000;

/// Model `m` as something to compare a later one with: its elements shared with it, and nothing derived.
fn bare(m: &Model) -> Model {
    let mut of = m.clone();
    of.derived = Default::default();
    of
}

fn changed(m: &Model, before: &Model) -> BTreeSet<Id> {
    m.elements.revision_snapshot().changed_since(&before.elements.revision_snapshot())
}

/// [`depends::reached`], of a schedule of `cat`: a keynote legend says which of its elements are tagged, so a tag reaches it too.
fn still(m: &Model, before: &Model, cat: &str, reach: Reach, changed: &BTreeSet<Id>) -> Option<BTreeSet<Id>> {
    let tag = |id: &Id| [before, m].into_iter().any(|m| matches!(m.elements.get(*id), Some(Element::Tag(_))));
    // A view may be of any kind and stand on any sheet. A sheet's scale is its viewports', and its revisions are those of the clouds it shows: anything drawn may reach a schedule
    // of sheets, of clouds or of revisions.
    if matches!(cat, "sheet" | "view" | crate::revisions::CLOUD | crate::revisions::LIST) && !changed.is_empty() {
        return None;
    }
    if cat == KEYNOTE && changed.iter().any(tag) {
        return None;
    }
    depends::reached(m, before, reach, changed)
}

/// Schedule `sc`'s table, the one made before while nothing built and no setting of the project has changed.
pub(super) fn settled(m: &Model, key: &TableKey, sc: &Schedule, on: Option<Id>) -> Result<Arc<Table>, String> {
    // A view that shows other elements changes nothing built, so it is told by what it shows.
    let only = super::listed_only(m, sc, on).filter(|_| sc.takeoff.is_none());
    let store = m.derived.schedule_rows();
    if let Ok(s) = store.lock()
        && let Some(k) = s.settled.get(key)
        && k.sc == *sc
        && k.only == only
        && k.of.same_settings(m)
        && still(m, &k.of, &category(&sc.of), Reach::Whole, &changed(m, &k.of)).is_some()
    {
        return Ok(Arc::clone(&k.table));
    }
    let table = Arc::new(super::table_on(m, sc, on)?);
    if let Ok(mut s) = store.lock() {
        s.settled.retain(|key, _| standing(m, key));
        if table.rows.len() * table.columns.len() <= CELLS {
            s.settled.insert(key.clone(), Settled { sc: sc.clone(), only, of: bare(m), table: Arc::clone(&table) });
        }
    }
    Ok(table)
}

/// Whether the schedule at `key` is still the project's.
fn standing(m: &Model, key: &TableKey) -> bool {
    match key {
        TableKey::Element(g) => m.elements.id(*g).is_some(),
        TableKey::OnSheet(g, sheet) => m.elements.id(*g).is_some() && m.elements.id(*sheet).is_some(),
        TableKey::Builtin(_) => true,
        TableKey::WithHidden(key) | TableKey::Checked(key) => standing(m, key),
    }
}

/// The most bytes of rows kept; a schedule past what is left is made whole each time.
const BYTES: usize = 256 << 20;

fn bytes_of(rows: &[Arc<Made>]) -> usize {
    let text = |v: &Value| v.as_str().map_or(0, str::len);
    let row = |r: &Arc<Made>| {
        96 + r.cells.iter().chain(&r.heads).map(|v| 40 + text(v)).sum::<usize>()
            + r.keys.iter().map(|k| 72 + k.lower.len() + k.text.len()).sum::<usize>()
    };
    rows.iter().map(row).sum()
}

/// Schedule `sc`'s table on sheet `on`, as [`super::table_on`] makes it, from the rows kept of the schedule at `key` where they still stand.
pub(super) fn table(m: &Model, key: &TableKey, sc: &Schedule, on: Option<Id>) -> Result<Table, String> {
    let store: Arc<Mutex<Store>> = m.derived.schedule_rows();
    let mut keep = None;
    let defined = |f: &Field| -> Defined {
        let format = f.format.clone().filter(|_| sc.calculate == Calculate::Shown);
        (f.name.clone(), f.formula.clone(), f.kind, f.units, format, f.of_row)
    };
    let made = super::table_of(m, sc, on, None, &mut |maker| {
        let definition = Definition {
            cat: maker.cat.to_string(),
            categories: sc.categories.clone(),
            fields: maker.fields.iter().map(defined).collect(),
            calculate: sc.calculate,
            filters: sc.filters.clone(),
            matching: sc.matching,
            sort: maker.sort.iter().map(|(n, down)| (n.to_string(), *down)).collect(),
            order: sc.sort.iter().map(|s| s.order.clone()).collect(),
            headed: maker.headed(),
        };
        // Taken out while it is worked on, so no other table waits for this one.
        let old = store.lock().ok().and_then(|mut s| s.kept.remove(key));
        let found = old.filter(|k| k.definition == definition && k.of.same_settings(m)).and_then(|k| brought_up(maker, k));
        let (rows, loose, _count) = match found {
            Some((rows, loose, n)) => (rows, loose, Some(n)),
            None => {
                let loose = if maker.plain() { loose(m, &maker.elements()) } else { BTreeSet::new() };
                (maker.all(), loose, None)
            }
        };
        let bytes = bytes_of(&rows);
        keep = Some(Kept {
            definition,
            of: bare(m),
            rows: rows.clone(),
            loose,
            bytes,
            #[cfg(test)]
            made: _count,
        });
        rows
    })?;
    if let (Some(k), Ok(mut s)) = (keep, store.lock()) {
        // Schedules deleted since let go of theirs.
        s.kept.retain(|key, _| standing(m, key));
        if s.kept.values().map(|k| k.bytes).sum::<usize>() + k.bytes <= BYTES {
            s.kept.insert(key.clone(), k);
        }
    }
    #[cfg(test)]
    {
        let whole = super::table_on(m, sc, on)?;
        assert_eq!(
            (&made.rows, &made.ids, &made.totals, &made.bands),
            (&whole.rows, &whole.ids, &whole.totals, &whole.bands),
            "the kept rows of {} are not the table's",
            sc.name
        );
    }
    Ok(made)
}

fn loose(m: &Model, ids: &[Id]) -> BTreeSet<Id> {
    ids.iter().copied().filter(|id| m.elements.get(*id).is_some_and(depends::loose)).collect()
}

/// The rows kept, brought up to `maker`'s model by what changed since, with what is loose now and how many were asked for again;
/// none where an edit may reach any of them.
fn brought_up(maker: &Maker, kept: Kept) -> Option<(Vec<Arc<Made>>, BTreeSet<Id>, usize)> {
    let m = maker.m;
    let names = maker.names();
    let reach =
        if maker.plain() { depends::reach(m, maker.cat, &listed(maker.sc), names.iter().map(String::as_str)) } else { Reach::Whole };
    let mut ids: BTreeSet<Id> = still(m, &kept.of, maker.cat, reach, &changed(m, &kept.of))?;
    let Kept { mut rows, loose: mut free, .. } = kept;
    if ids.is_empty() {
        return Some((rows, free, 0));
    }
    // As many as this are as soon made whole, on every core.
    if ids.len() * 4 > rows.len().max(1024) {
        return None;
    }
    free.retain(|id| !ids.contains(id));
    ids.extend(free.iter().copied());
    rows.retain(|r| !ids.contains(&r.id));
    // Those it has rows of, among them what no longer is, or is of another category now.
    let ids: Vec<Id> = ids.into_iter().filter(|id| maker.has(*id)).collect();
    free.extend(loose(m, &ids));
    let rows = maker.again(rows, &ids);
    Some((rows, free, ids.len()))
}

#[cfg(test)]
impl Store {
    /// How many elements' rows were made the last time the schedule at `key` was asked for; none where it was made whole.
    pub(super) fn made(&self, key: &TableKey) -> Option<usize> {
        self.kept.get(key)?.made
    }
}
