//! Groups and arrays in a family, as Revit's family document has them: Create Group makes some of its symbols one group,
//! and Array repeats a group (Group and Associate) in a row, round a centre or in rows and columns, as the project's
//! `array` lays its items out ([`crate::array::Array::motion`]).
//!
//! A group ([`Group`]) names its symbols by GUID; they stay the family's symbols, drawn and edited as any. Groups of one
//! name are one type, each the same symbols moved, turned or mirrored: [`Family::regroup`] makes the others what the one
//! edited now is, each where it stands. A copy of a whole group is another of its name. An array ([`GroupArray`]) repeats a group's symbols: its first item is the group itself, the
//! others are worked out wherever the family is drawn ([`Family::arrayed`]), never stored. So its count and its spacing may
//! be formulas of the family's parameters, as Revit labels an array's count: a type with another count draws another
//! number of items.
//!
//! A group may be of 3D parts instead, forms and nested instances: muntins, louvers, dentils, shelves. Its array lays them out
//! in a plane of the family ([`GroupArray::host`]), so they may go up as well as along, or turn round that plane's normal;
//! `fit` between spaces them evenly over the reach with neither end taken, as a sash's bars, from where the parts are drawn;
//! and its count may come to none. Each part is built once and moved to each item ([`Family::repeats`]).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::nested::Placed;
use super::sketch::{FormCurve, FormLine};
use super::{Expr, Family, PlaneRef, Symbol, Val};
use crate::array::{Array, Fit, Kind, MAX_ITEMS, Rigid};
use crate::geom::P2;
use crate::ids::Guid;

/// The most groups a family may hold, and the most arrays.
pub const MAX_GROUPS: usize = 1000;

/// The most copies of its forms and nested instances a family's arrays make together, for one type.
pub const MAX_COPIES: usize = 2000;

/// The most times a family's forms are cut where its arrays put them or their cutters, for one type.
pub const MAX_CUTS: usize = 100_000;

/// A group of a family's symbols: its type's name and its symbols. Where it stands is where its symbols are: another of its
/// name is the same symbols moved, turned or mirrored. Or a group of its 3D parts, `forms` and `instances` (nested ones), by
/// their GUIDs: never of both symbols and parts, and with a name of its own.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Group {
    #[serde(default, skip_serializing_if = "Guid::is_nil")]
    pub guid: Guid,
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub symbols: Vec<Guid>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forms: Vec<Guid>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub instances: Vec<Guid>,
}

impl Group {
    /// Whether it is of 3D parts: forms or nested instances.
    pub fn solid(&self) -> bool {
        !self.forms.is_empty() || !self.instances.is_empty()
    }

    fn is_empty(&self) -> bool {
        self.symbols.is_empty() && !self.solid()
    }
}

/// A group repeated, as Revit's Array with Group and Associate: the group is the first item, the others where its kind and
/// `fit` lay them out from it. `count`, `rows`, the reach and the angle are numbers or formulas of the family's parameters.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroupArray {
    #[serde(default, skip_serializing_if = "Guid::is_nil")]
    pub guid: Guid,
    /// The group repeated, by its GUID.
    pub group: Guid,
    #[serde(default)]
    pub kind: Kind,
    /// Items along it, the first among them (a matrix's columns). Not read while a `spacing` sets how many.
    #[serde(default = "two")]
    pub count: Expr,
    /// A linear array over its whole reach: the spacing that sets how many items it has, in place of `count`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spacing: Option<Spacing>,
    /// A matrix's rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rows: Option<Expr>,
    #[serde(default, skip_serializing_if = "is_second")]
    pub fit: Fit,
    /// Linear and matrix: where `fit` says the items reach from the first, mm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<[Expr; 2]>,
    /// A matrix's rows: where they reach from the first, as `to`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to2: Option<[Expr; 2]>,
    /// Radial: the point the items turn round.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub centre: Option<[Expr; 2]>,
    /// Radial: how far, degrees counter-clockwise, `fit` says the items reach.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle: Option<Expr>,
    /// 3D parts: the plane of the family whose axes `to`, `to2` and `centre` are in, and whose normal a radial array turns
    /// round (Ref. Level when none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<PlaneRef>,
}

impl Default for GroupArray {
    fn default() -> GroupArray {
        GroupArray {
            guid: Guid::default(),
            group: Guid::default(),
            kind: Kind::Linear,
            count: two(),
            spacing: None,
            rows: None,
            fit: Fit::Second,
            to: None,
            to2: None,
            centre: None,
            angle: None,
            host: None,
        }
    }
}

fn two() -> Expr {
    Expr::Number(2.0)
}

/// A spacing, center to center, that sets how many items an array's reach takes: a number, mm, or a formula.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Spacing {
    /// The fewest items that stand no more than it apart.
    Most(Expr),
    /// The most items that stand no less than it apart.
    Least(Expr),
}

impl Spacing {
    pub fn length(&self) -> &Expr {
        match self {
            Spacing::Most(e) | Spacing::Least(e) => e,
        }
    }

    fn length_mut(&mut self) -> &mut Expr {
        match self {
            Spacing::Most(e) | Spacing::Least(e) => e,
        }
    }

    /// How many items `reach` takes, `apart` its length worked out, laid out by `fit`.
    fn items(&self, reach: f64, apart: f64, fit: Fit) -> f64 {
        let spaces = super::rounded(reach / apart, if matches!(self, Spacing::Most(_)) { f64::ceil } else { f64::floor });
        match fit {
            Fit::Last | Fit::Second => spaces + 1.0,
            Fit::LastSpace => spaces,
            Fit::Between => (spaces - 1.0).max(0.0),
        }
    }
}

fn is_second(f: &Fit) -> bool {
    *f == Fit::Second
}

impl GroupArray {
    /// Every number or formula it holds.
    pub fn exprs(&self) -> impl Iterator<Item = &Expr> {
        let pairs = self.to.iter().chain(&self.to2).chain(&self.centre).flatten();
        std::iter::once(&self.count).chain(&self.rows).chain(pairs).chain(&self.angle).chain(self.spacing.as_ref().map(Spacing::length))
    }

    pub fn exprs_mut(&mut self) -> impl Iterator<Item = &mut Expr> {
        let pairs = self.to.iter_mut().chain(&mut self.to2).chain(&mut self.centre).flatten();
        std::iter::once(&mut self.count)
            .chain(&mut self.rows)
            .chain(pairs)
            .chain(&mut self.angle)
            .chain(self.spacing.as_mut().map(Spacing::length_mut))
    }

    /// Its layout for `values`: the project's array of its numbers worked out, the first item at the origin.
    pub fn layout(&self, values: &BTreeMap<String, Val>) -> Result<Array, String> {
        self.layout_from(1, values)
    }

    /// [`GroupArray::layout`] of `least` items or more: an array of 3D parts may come to none.
    pub fn layout_from(&self, least: usize, values: &BTreeMap<String, Val>) -> Result<Array, String> {
        let n = |e: &Expr| super::worth(e, values);
        let whole = |x: f64, what: &str| -> Result<usize, String> {
            let k = x.round();
            if !(least as f64..=MAX_ITEMS as f64).contains(&k) {
                return Err(format!("its {what} comes to {x}; it takes {least} to {MAX_ITEMS}"));
            }
            Ok(k as usize)
        };
        let rows = match &self.rows {
            Some(r) if self.kind == Kind::Matrix => whole(n(r)?, "rows")?,
            _ => 1,
        };
        let pair = |p: &Option<[Expr; 2]>| -> Result<P2, String> {
            match p {
                Some([x, y]) => Ok(P2(n(x)?, n(y)?)),
                None => Ok(P2(0.0, 0.0)),
            }
        };
        let (to, to2, centre) = (pair(&self.to)?, pair(&self.to2)?, pair(&self.centre)?);
        let count = match &self.spacing {
            Some(s) => {
                let apart = n(s.length())?;
                if !(apart.is_finite() && apart > 0.0) {
                    return Err(format!("its spacing comes to {apart}; it takes more than 0"));
                }
                whole(s.items(to.length(), apart, self.fit), "count")?
            }
            None => whole(n(&self.count)?, "count")?,
        };
        let angle = match &self.angle {
            Some(a) => n(a)?,
            None => 0.0,
        };
        // A formula's number held to what a model can hold: no item off at infinity.
        let far = |x: f64| !x.is_finite() || x.abs() > crate::model::MAX_COORD;
        if [to.0, to.1, to2.0, to2.1, centre.0, centre.1].into_iter().any(far) || !angle.is_finite() || angle.abs() > 360.0 {
            return Err(format!("its places come to more than {} mm, or its angle to more than 360°", crate::model::MAX_COORD));
        }
        Ok(Array { kind: self.kind, count, rows, fit: self.fit, to, to2, centre, angle, ..Array::default() })
    }

    /// What takes the first item to each of the others, for `values`.
    pub fn motions(&self, values: &BTreeMap<String, Val>) -> Result<Vec<Rigid>, String> {
        let a = self.layout(values)?;
        Ok((1..a.items()).map(|i| a.motion(i)).collect())
    }

    /// What takes the parts of an array of 3D parts, as drawn, to each item in its plane's axes: each with its row and column.
    /// None where its count comes to none.
    pub fn item_motions(&self, values: &BTreeMap<String, Val>) -> Result<Vec<(usize, usize, Rigid)>, String> {
        let mut a = self.layout_from(0, values)?;
        let (count, rows) = (a.count, if self.kind == Kind::Matrix { a.rows } else { 1 });
        if count.saturating_mul(rows) > MAX_ITEMS {
            return Err(format!("its {count} columns of {rows} are more than {MAX_ITEMS} items"));
        }
        // Between its ends: laid out as one more each way a space apart, the place where the parts are drawn left out.
        let skip = usize::from(self.fit == Fit::Between);
        let matrix = usize::from(self.kind == Kind::Matrix);
        if skip == 1 {
            (a.fit, a.count, a.rows) = (Fit::LastSpace, count + 1, rows + matrix);
        }
        let motion = |r: usize, c: usize| a.motion((r + skip * matrix) * a.count + c + skip);
        Ok((0..rows).flat_map(|r| (0..count).map(move |c| (r, c))).map(|(r, c)| (r, c, motion(r, c))).collect())
    }

    /// Whether, of `items`, none stands where the parts are drawn: between its ends, or with none at all.
    fn leaves_drawn(&self, items: usize) -> bool {
        self.fit == Fit::Between || items == 0
    }

    /// Where each item of an array of 3D parts stands for `values`, `frame` its plane's.
    fn places(&self, values: &BTreeMap<String, Val>, frame: &super::Frame) -> Result<Vec<Item>, String> {
        let motions = self.item_motions(values)?;
        Ok(motions.into_iter().map(|(row, column, r)| Item { row, column, place: Placed::moved(frame, &r) }).collect())
    }

    /// Whether it is sound as numbers go, whatever the values: a kind a family arrays by, each place it needs given.
    fn check(&self) -> Result<(), String> {
        if self.spacing.is_some() && (self.kind != Kind::Linear || self.fit == Fit::Second) {
            return Err("a `spacing` sets how many items a linear array has over its whole reach: `fit` last, last_space or between".into());
        }
        match self.kind {
            Kind::Linear if self.to.is_none() => Err("a linear array needs `to`, where its items reach".into()),
            Kind::Matrix if self.to.is_none() || self.to2.is_none() || self.rows.is_none() => {
                Err("a matrix needs `to` and `to2`, where its columns and rows reach, and `rows`".into())
            }
            Kind::Radial if self.centre.is_none() || self.angle.is_none() => {
                Err("a radial array needs its `centre` and the `angle` its items reach".into())
            }
            Kind::Path => Err("a family's array is linear, radial or a matrix: it follows no path".into()),
            _ => Ok(()),
        }
    }
}

/// One item of an array of 3D parts: its row (a matrix's) and its place along it, the first 0 of each, and what takes the
/// parts as drawn to it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Item {
    row: usize,
    column: usize,
    pub(super) place: Placed,
}

impl Item {
    /// A part no array repeats, where it is drawn.
    pub(super) const ONLY: Item = Item { row: 0, column: 0, place: Placed::HERE };
    /// The drawn part itself, where the Family Editor shows it though no item stands there.
    const DRAWN: Item = Item { row: MAX_ITEMS, column: 0, place: Placed::HERE };

    /// The GUID it is known by, an item of nested instance `of`: the instance's own for the first, else worked out from that,
    /// its row and its column, so an item is the same one whatever the counts are.
    pub(super) fn guid(&self, of: Guid) -> Guid {
        item_guid(of, self.row, self.column)
    }
}

/// Where an array puts its group's parts: the array's place in the family's list, and its items.
#[derive(Clone, Debug)]
pub(super) struct Repeat {
    pub(super) array: usize,
    pub(super) items: Arc<Vec<Item>>,
}

/// Where a family's arrays put its 3D parts for a type, by the part's GUID: a part in none stands where it is drawn.
pub(super) type Repeats = HashMap<Guid, Repeat>;

/// The items of part `of`: where its array puts it, or where it is drawn.
pub(super) fn items_of(repeats: &Repeats, of: Guid) -> &[Item] {
    repeats.get(&of).map_or(&[Item::ONLY], |r| r.items.as_slice())
}

fn item_guid(of: Guid, row: usize, column: usize) -> Guid {
    if (row, column) == (0, 0) {
        return of;
    }
    let x = of.as_u128();
    Guid::seeded(crate::model::mix((x >> 64) as u64) ^ x as u64, ((row as u64) << 32) | column as u64)
}

impl Family {
    /// Where its arrays put each form and nested instance they repeat, for `values`. The caller flexes it first, so an array's
    /// plane is where its dimensions put it.
    pub(super) fn repeats(&self, values: &BTreeMap<String, Val>) -> Result<Repeats, String> {
        let mut out = Repeats::new();
        let mut copies = 0usize;
        for (k, a) in self.arrays.iter().enumerate() {
            let Some(g) = self.groups.iter().find(|g| g.guid == a.group && g.solid()) else { continue };
            let said = |e: String| format!("array {}: {e}", k + 1);
            let frame = self.frame(&a.host.unwrap_or_default()).map_err(|e| said(format!("its host: {e}")))?;
            let mut items = a.places(values, &frame).map_err(said)?;
            copies = copies.saturating_add(items.len().saturating_mul(g.forms.len() + g.instances.len()));
            if copies > MAX_COPIES {
                return Err(said(format!("the family's arrays make more than {MAX_COPIES} copies of its forms and nested families")));
            }
            if self.show_drawn && a.leaves_drawn(items.len()) {
                items.push(Item::DRAWN);
            }
            let items = Arc::new(items);
            for part in g.forms.iter().chain(&g.instances) {
                out.insert(*part, Repeat { array: k, items: items.clone() });
            }
        }
        Ok(out)
    }

    /// The forms and nested instances drawn where no item of their array stands for `values`, by their places: what the Family
    /// Editor shows apart, to be edited, though the family placed has nothing there.
    pub fn drawn_apart(&self, values: &BTreeMap<String, Val>) -> (Vec<usize>, Vec<usize>) {
        let (mut forms, mut instances) = (Vec::new(), Vec::new());
        for a in &self.arrays {
            let Some(g) = self.groups.iter().find(|g| g.guid == a.group && g.solid()) else { continue };
            if a.item_motions(values).is_ok_and(|m| a.leaves_drawn(m.len())) {
                forms.extend(self.forms.iter().enumerate().filter(|(_, f)| g.forms.contains(&f.guid)).map(|(i, _)| i));
                instances.extend(self.nested_instances.iter().enumerate().filter(|(_, n)| g.instances.contains(&n.guid)).map(|(i, _)| i));
            }
        }
        (forms, instances)
    }

    /// The nested instance the GUID `g` names, by its place: its own, or an item's of an array of it ([`item_guid`]).
    pub(crate) fn instance_named(&self, g: Guid) -> Option<usize> {
        if g.is_nil() {
            return None;
        }
        self.nested_instances.iter().position(|i| i.guid == g).or_else(|| {
            let parts = |a: &GroupArray| self.groups.iter().find(|x| x.guid == a.group).map(|x| x.instances.as_slice()).unwrap_or_default();
            // The first row of each, all a linear or a radial array has, its first items first in every array, so that one of
            // many arrays is found in a few tries; then the rows a matrix may have: no more items than MAX_ITEMS either way.
            let arrayed: Vec<Guid> = self.arrays.iter().flat_map(parts).copied().collect();
            let first = (0..MAX_ITEMS).find_map(|c| arrayed.iter().find(|of| item_guid(**of, 0, c) == g));
            let in_row = |of: Guid, r: usize| (0..MAX_ITEMS / (r + 1)).any(|c| item_guid(of, r, c) == g);
            let of = *first.or_else(|| {
                let matrices = self.arrays.iter().filter(|a| a.kind == Kind::Matrix);
                matrices.flat_map(parts).find(|of| (1..MAX_ITEMS).any(|r| in_row(**of, r)))
            })?;
            self.nested_instances.iter().position(|i| i.guid == of)
        })
    }

    /// The group symbol `guid` is in, if any.
    pub fn group_of(&self, guid: Guid) -> Option<&Group> {
        if guid.is_nil() {
            return None;
        }
        self.groups.iter().find(|g| g.symbols.contains(&guid))
    }

    /// The motion from a symbol to its array item. Item zero is the original symbol.
    pub fn symbol_array_motion(&self, g: Guid, item: usize, values: &BTreeMap<String, Val>) -> Result<Rigid, String> {
        if item == 0 {
            return Ok(Rigid::NONE);
        }
        let array = self
            .group_of(g)
            .and_then(|group| self.arrays.iter().find(|a| a.group == group.guid))
            .ok_or("the symbol no longer belongs to an array")?;
        let layout = array.layout(values)?;
        if item >= layout.items() {
            return Err(format!("the array has no item {}", item + 1));
        }
        Ok(layout.motion(item))
    }

    /// For each symbol (by its GUID) of a group an array repeats, what takes it to each of the array's other items, for
    /// `values`: what the family draws it again by.
    pub fn arrayed(&self, values: &BTreeMap<String, Val>) -> Result<HashMap<Guid, Vec<Rigid>>, String> {
        let mut out: HashMap<Guid, Vec<Rigid>> = HashMap::new();
        for (k, a) in self.arrays.iter().enumerate() {
            // An array of 3D parts is the solids' (`Family::repeats`), and may be of none.
            let Some(g) = self.groups.iter().find(|g| g.guid == a.group && !g.solid()) else { continue };
            let motions = a.motions(values).map_err(|e| format!("array {}: {e}", k + 1))?;
            for s in &g.symbols {
                out.entry(*s).or_default().extend(motions.iter().copied());
            }
        }
        Ok(out)
    }

    /// Groups and arrays checked: each group named, of symbols the family has (each in one group alone); groups of one name
    /// holding as many symbols; each array of a group the family has, one array to a group, sound as numbers go.
    pub(super) fn check_groups(&self) -> Result<(), String> {
        if self.groups.len() > MAX_GROUPS || self.arrays.len() > MAX_GROUPS {
            return Err(format!("a family holds up to {MAX_GROUPS} groups and as many arrays"));
        }
        let have: BTreeSet<Guid> = self.symbols.iter().map(|s| s.guid).filter(|g| !g.is_nil()).collect();
        let forms: BTreeSet<Guid> = self.forms.iter().map(|f| f.guid).filter(|g| !g.is_nil()).collect();
        let instances: BTreeSet<Guid> = self.nested_instances.iter().map(|i| i.guid).filter(|g| !g.is_nil()).collect();
        let mut solids: BTreeSet<&str> = BTreeSet::new();
        let mut taken: BTreeSet<Guid> = BTreeSet::new();
        let mut sizes: BTreeMap<&str, usize> = BTreeMap::new();
        for (i, g) in self.groups.iter().enumerate() {
            let said = |e: &str| format!("group {} ({}): {e}", i + 1, g.name);
            if g.name.trim().is_empty() || g.name.chars().count() > crate::graphics::MAX_NAME {
                return Err(said(&format!("its name takes 1 to {} characters", crate::graphics::MAX_NAME)));
            }
            if g.is_empty() {
                return Err(said("it holds no symbols, forms or nested instances"));
            }
            if g.solid() && !g.symbols.is_empty() {
                return Err(said("it holds symbols or 3D parts (forms, nested instances), not both"));
            }
            for (what, listed, there) in
                [("symbol", &g.symbols, &have), ("form", &g.forms, &forms), ("nested instance", &g.instances, &instances)]
            {
                for s in listed {
                    if !there.contains(s) {
                        return Err(said(&format!("it names a {what} the family hasn't: {s}")));
                    }
                    if !taken.insert(*s) {
                        return Err(said(&format!("{what} {s} is in another group too")));
                    }
                }
            }
            if (g.solid() && sizes.contains_key(g.name.as_str())) || solids.contains(g.name.as_str()) {
                return Err(said("a group of 3D parts takes a name of its own"));
            }
            if g.solid() {
                solids.insert(&g.name);
            } else if let Some(n) = sizes.insert(g.name.as_str(), g.symbols.len())
                && n != g.symbols.len()
            {
                return Err(said("groups of one name hold the same symbols, as many of them"));
            }
        }
        let mut arrayed: BTreeSet<Guid> = BTreeSet::new();
        for (k, a) in self.arrays.iter().enumerate() {
            let said = |e: &str| format!("array {}: {e}", k + 1);
            let Some(g) = self.groups.iter().find(|g| g.guid == a.group && !g.guid.is_nil()) else {
                return Err(said("it repeats a group the family hasn't"));
            };
            if !g.solid() && (a.host.is_some() || a.fit == Fit::Between) {
                return Err(said("a `host` and `fit` between are for an array of forms or nested instances; its group is of symbols"));
            }
            if let Some(h) = &a.host {
                self.frame(h).map_err(|e| said(&format!("its host: {e}")))?;
            }
            if !arrayed.insert(a.group) {
                return Err(said("its group is another array's already"));
            }
            a.check().map_err(|e| said(&e))?;
        }
        Ok(())
    }

    /// Its groups holding only the symbols it has: a group left with none goes, and an array of a group gone goes with it.
    pub fn prune_groups(&mut self) {
        let have: BTreeSet<Guid> = self.symbols.iter().map(|s| s.guid).filter(|g| !g.is_nil()).collect();
        let forms: BTreeSet<Guid> = self.forms.iter().map(|f| f.guid).filter(|g| !g.is_nil()).collect();
        let instances: BTreeSet<Guid> = self.nested_instances.iter().map(|i| i.guid).filter(|g| !g.is_nil()).collect();
        for g in &mut self.groups {
            g.symbols.retain(|s| have.contains(s));
            g.forms.retain(|f| forms.contains(f));
            g.instances.retain(|i| instances.contains(i));
        }
        self.groups.retain(|g| !g.is_empty());
        let groups: BTreeSet<Guid> = self.groups.iter().map(|g| g.guid).collect();
        self.arrays.retain(|a| groups.contains(&a.group));
    }

    /// The other groups of group `edited`'s name made what it is now, `before` its symbols as they were: each other one
    /// stood as `before` moved, turned or mirrored (its points matched in order), and is the edited one taken there. Their
    /// symbols keep their GUIDs where the edited one has as many as before, by their order; else they are new. A point that
    /// is a formula is worked out for `values`. What any array repeats follows, since it repeats the group.
    pub fn regroup(&mut self, edited: Guid, before: &[Symbol], values: &BTreeMap<String, Val>) {
        let Some(e) = self.groups.iter().find(|g| g.guid == edited).cloned() else { return };
        let by_guid: HashMap<Guid, Symbol> = self.symbols.iter().filter(|s| !s.guid.is_nil()).map(|s| (s.guid, s.clone())).collect();
        let members: Vec<Symbol> = e.symbols.iter().filter_map(|g| by_guid.get(g).cloned()).collect();
        let from: Vec<P2> = before.iter().flat_map(|s| points(s, values)).collect();
        let others: Vec<usize> =
            (0..self.groups.len()).filter(|i| self.groups[*i].name == e.name && self.groups[*i].guid != edited).collect();
        for i in others {
            let g = self.groups[i].clone();
            let theirs: Vec<Symbol> = g.symbols.iter().filter_map(|s| by_guid.get(s).cloned()).collect();
            let to: Vec<P2> = theirs.iter().flat_map(|s| points(s, values)).collect();
            let Some(m) = Affine::fit(&from, &to) else { continue };
            let mut made: Vec<Symbol> = members.iter().map(|s| moved(s, &|p| m.map(p), m.turn(), values)).collect();
            if made.len() == g.symbols.len() {
                for (s, guid) in made.iter_mut().zip(&g.symbols) {
                    s.guid = *guid;
                    s.id = by_guid.get(guid).map(|o| o.id).unwrap_or_default();
                }
            } else {
                for s in &mut made {
                    (s.guid, s.id) = (Guid::new(), crate::ids::Id::default());
                }
            }
            // Its symbols out, the new ones where its first stood.
            let at = self.symbols.iter().position(|s| g.symbols.contains(&s.guid)).unwrap_or(self.symbols.len());
            self.symbols.retain(|s| !g.symbols.contains(&s.guid));
            let at = at.min(self.symbols.len());
            let guids = made.iter().map(|s| s.guid).collect();
            self.symbols.splice(at..at, made);
            self.groups[i].symbols = guids;
        }
    }
}

/// The points symbol `s` is drawn through, as written, for `values`: what a group's place is matched by.
fn points(s: &Symbol, values: &BTreeMap<String, Val>) -> Vec<P2> {
    let n = |e: &Expr| super::worth(e, values).unwrap_or(0.0);
    let p = |x: &Expr, y: &Expr| P2(n(x), n(y));
    let mut out: Vec<P2> = s.line.iter().map(|[x, y]| p(x, y)).collect();
    if let Some(c) = &s.arc {
        let (centre, r) = (p(&c.centre[0], &c.centre[1]), n(&c.radius));
        for a in [n(&c.from), n(&c.to)] {
            let (sin, cos) = a.to_radians().sin_cos();
            out.push(P2(centre.0 + r * cos, centre.1 + r * sin));
        }
        out.push(centre);
    }
    if let Some(c) = s.curve.as_ref().and_then(|c| c.curve(&mut |e| Ok(n(e))).ok()) {
        out.extend(c.points());
    }
    if let Some(d) = &s.dot {
        out.push(p(&d.centre[0], &d.centre[1]));
    }
    if let Some(l) = &s.text {
        out.push(p(&l.at[0], &l.at[1]));
    }
    if let Some(f) = &s.fill
        && let Ok(lines) = f.lines(&mut |e| Ok(n(e)))
    {
        out.extend(lines.iter().flat_map(|l| l.curve.points()));
    }
    if let Some(t) = &s.revisions {
        out.push(p(&t.at[0], &t.at[1]));
    }
    out
}

/// A map of the plan that keeps lengths: `x` and `y` where the axes go, `o` where the origin does. Mirrored where `x` turned
/// a quarter left isn't `y`.
#[derive(Clone, Copy, Debug)]
struct Affine {
    x: P2,
    y: P2,
    o: P2,
}

impl Affine {
    fn map(&self, p: P2) -> P2 {
        self.o + self.x * p.0 + self.y * p.1
    }

    /// How far it turns, degrees.
    fn turn(&self) -> f64 {
        self.x.1.atan2(self.x.0).to_degrees()
    }

    /// The map that takes points `a` to points `b`, one by one: worked out from the first, the one farthest from it, and the
    /// one farthest off the line between those, so a mirror shows. None where they aren't as many, or are all one point.
    fn fit(a: &[P2], b: &[P2]) -> Option<Affine> {
        if a.len() != b.len() || a.is_empty() {
            return None;
        }
        let far = (0..a.len()).max_by(|i, j| a[0].dist(a[*i]).total_cmp(&a[0].dist(a[*j])))?;
        let len = a[0].dist(a[far]);
        if len <= 1e-9 || (b[0].dist(b[far]) - len).abs() > 1e-3 * len.max(1.0) {
            return None;
        }
        // Each side's own axes: along the first to the far point, and square to it.
        let (ua, ub) = ((a[far] - a[0]).unit(), (b[far] - b[0]).unit());
        let off = |q: &[P2], u: P2, k: usize| u.cross(q[k] - q[0]);
        let side = (0..a.len()).max_by(|i, j| off(a, ua, *i).abs().total_cmp(&off(a, ua, *j).abs()))?;
        let mirrored = off(a, ua, side).abs() > 1e-6 && off(a, ua, side).signum() != off(b, ub, side).signum();
        let (va, vb) = (ua.perp(), if mirrored { ub.perp() * -1.0 } else { ub.perp() });
        // A point's place along `ua` and `va` from a[0] is its place along `ub` and `vb` from b[0].
        let x = ub * ua.0 + vb * va.0;
        let y = ub * ua.1 + vb * va.1;
        let o = b[0] - (x * a[0].0 + y * a[0].1);
        Some(Affine { x, y, o })
    }
}

/// Symbol `s` with its points taken through `f` and its text turned `turn` degrees more: a group placed elsewhere. A point
/// that is a formula is worked out for `values`, a number: a group's copy doesn't follow the parameters its original's
/// points name.
pub fn moved(s: &Symbol, f: &dyn Fn(P2) -> P2, turn: f64, values: &BTreeMap<String, Val>) -> Symbol {
    transformed(s, f, turn, 1.0, values)
}

/// [`moved`] by a map that also scales by `k` (Modify > Scale): an arc's radius, a dot's, a text's height and the width it
/// wraps at grow with it. Its numbers are worked out for `values`, so a formula in a moved symbol becomes its number.
pub fn transformed(s: &Symbol, f: &dyn Fn(P2) -> P2, turn: f64, k: f64, values: &BTreeMap<String, Val>) -> Symbol {
    let num = |e: &Expr| super::worth(e, values).unwrap_or(0.0);
    let to = |x: &Expr, y: &Expr| {
        let p = f(P2(num(x), num(y)));
        [Expr::Number(p.0), Expr::Number(p.1)]
    };
    let mut out = s.clone();
    out.line = s.line.iter().map(|[x, y]| to(x, y)).collect();
    if let Some(c) = &mut out.arc {
        // Its start where `f` takes it, and its sweep the other way round where `f` mirrors.
        let (centre, r, from, sweep) = (P2(num(&c.centre[0]), num(&c.centre[1])), num(&c.radius), num(&c.from), num(&c.to) - num(&c.from));
        let (sin, cos) = from.to_radians().sin_cos();
        let (c2, start) = (f(centre), f(P2(centre.0 + r * cos, centre.1 + r * sin)));
        let o = f(P2(0.0, 0.0));
        let kept = (f(P2(1.0, 0.0)) - o).cross(f(P2(0.0, 1.0)) - o) >= 0.0;
        let from = (start.1 - c2.1).atan2(start.0 - c2.0).to_degrees();
        c.centre = [Expr::Number(c2.0), Expr::Number(c2.1)];
        if k != 1.0 {
            c.radius = Expr::Number(r * k);
        }
        c.from = Expr::Number(from);
        c.to = Expr::Number(from + if kept { sweep } else { -sweep });
    }
    if let Some(d) = &mut out.dot {
        d.centre = to(&d.centre[0], &d.centre[1]);
        if k != 1.0 {
            d.radius = Expr::Number(num(&d.radius) * k);
        }
    }
    if let Some(l) = &mut out.text {
        l.at = to(&l.at[0], &l.at[1]);
        if k != 1.0 {
            l.height = Expr::Number(num(&l.height) * k);
            l.wrap = l.wrap.as_ref().map(|w| Expr::Number(num(w) * k));
        }
        if turn != 0.0 {
            let a = l.angle.as_ref().map(num).unwrap_or(0.0) + turn;
            l.angle = Some(Expr::Number(a));
        }
    }
    // Each line's points (its ends, a centre, a spline's points) where `f` takes them, an arc turning the other way and an
    // ellipse turned over where `f` mirrors, their radii scaled; all as numbers.
    let o = f(P2(0.0, 0.0));
    let kept = (f(P2(1.0, 0.0)) - o).cross(f(P2(0.0, 1.0)) - o) >= 0.0;
    let sized = |l: &mut FormLine| match &mut l.curve {
        FormCurve::Circle { radius, .. } => *radius = Expr::Number(num(radius) * k),
        FormCurve::Ellipse { radii, angle, span, .. } => {
            radii.iter_mut().for_each(|r| *r = Expr::Number(num(r) * k));
            angle.iter_mut().chain(span.iter_mut().flatten()).for_each(|a| *a = Expr::Number(num(a)));
        }
        FormCurve::Line { turn, .. } => turn.iter_mut().for_each(|t| *t = Expr::Number(num(t))),
        FormCurve::Spline { .. } | FormCurve::Fit { .. } => {}
    };
    if let Some(c) = &mut out.curve {
        let l = c.line_mut();
        l.map_points(|[x, y]| to(x, y), !kept);
        sized(l);
    }
    if let Some(fill) = &mut out.fill {
        for l in &mut fill.sketch {
            l.map_points(|[x, y]| to(x, y), !kept);
            sized(l);
        }
    }
    if let Some(t) = &mut out.revisions {
        t.at = to(&t.at[0], &t.at[1]);
        t.turn(turn);
        if k != 1.0 {
            for e in t.sizes_mut() {
                *e = Expr::Number(num(e) * k);
            }
        }
    }
    out
}
