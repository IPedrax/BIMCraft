//! Fields a schedule reads from what its element belongs to: `From Room: Name`, `To Room: Number`, `Room: Area`, `Host: Type`,
//! `Level: Elevation`, `Project: Client Name`. A name says the source, then that source's own field, so a source's fields are
//! the fields of its category's schedule and hold what they hold there. In a formula such a name goes in brackets:
//! `[To Room: Area]`.

use std::cell::RefCell;
use std::collections::BTreeMap;

use bimcraft_i18n::msg;
use serde_json::Value;

use super::{Kind, MULTI, Reckoning, Row, fields, measured, of_finishes};
use crate::commands::{Parts, element_facts_of};
use crate::geom::P2;
use crate::ids::{Guid, Id};
use crate::model::{Element, Model, Opening, Schedule};
use crate::rooms::Rooms;

/// Where a field is read from, beyond its element.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The room a component stands in, or an opening opens into.
    Room,
    /// The room on the side of the wall an opening's face turns away from.
    FromRoom,
    /// The room on the side it opens to.
    ToRoom,
    /// The wall, floor or roof it stands in.
    Host,
    Level,
    Project,
    /// The linked model it is of.
    Link,
}

pub const ALL: [(Source, &str); 7] = [
    (Source::Room, msg!("Room")),
    (Source::FromRoom, msg!("From Room")),
    (Source::ToRoom, msg!("To Room")),
    (Source::Host, msg!("Host")),
    (Source::Level, msg!("Level")),
    (Source::Project, msg!("Project")),
    (Source::Link, msg!("Link")),
];

/// `name` as a source and that source's field; none for a field of the element itself.
pub fn split(name: &str) -> Option<(Source, &str)> {
    let (from, field) = name.split_once(": ")?;
    ALL.iter().find(|(_, n)| *n == from).map(|(s, _)| (*s, field))
}

impl Schedule {
    /// Field `from`, now `to`, wherever it names it: its own where `reads(None)`, and one read from a source where `reads` it.
    pub(crate) fn rename_field(&mut self, from: &str, to: &str, reads: &dyn Fn(Option<Source>) -> bool) {
        let mut names: Vec<(String, String)> =
            ALL.iter().filter(|(s, _)| reads(Some(*s))).map(|(_, n)| (format!("{n}: {from}"), format!("{n}: {to}"))).collect();
        if reads(None) {
            names.push((from.to_string(), to.to_string()));
        }
        let swap = |n: &mut String| {
            if let Some((_, to)) = names.iter().find(|(from, _)| from == n) {
                *n = to.clone();
            }
        };
        for f in &mut self.fields {
            match &mut f.formula {
                Some(text) => {
                    for (from, to) in &names {
                        *text = super::formula::renamed(text, from, to);
                    }
                }
                None => swap(&mut f.name),
            }
        }
        self.sort.iter_mut().for_each(|s| swap(&mut s.field));
        self.filters.iter_mut().flat_map(|r| std::iter::once(&mut r.field).chain(&mut r.to)).for_each(swap);
        self.conditional.iter_mut().flat_map(|c| std::iter::once(&mut c.field).chain(&mut c.to)).for_each(swap);
        self.overrides.iter_mut().filter_map(|o| o.field.as_mut()).for_each(swap);
        for (from, to) in &names {
            super::check::renamed(self, from, to);
        }
    }

    /// Project parameter `name` of the categories `gone` no longer there: its columns, its filters and its sorting taken off.
    pub(crate) fn drop_parameter(&mut self, name: &str, gone: &[String]) {
        self.within(|sc| sc.drop_parameter(name, gone));
        let of = self.category().to_string();
        let sources = ALL.iter().filter(|(s, _)| s.reads(&of, gone)).map(|(_, n)| format!("{n}: {name}"));
        let own = gone.contains(&of).then(|| name.to_string());
        for name in sources.chain(own).collect::<Vec<_>>() {
            self.fields.retain(|f| f.name != name || f.formula.is_some());
            self.sort.retain(|s| s.field != name);
            self.conditional.retain(|c| c.field != name && c.to.as_ref() != Some(&name));
            self.overrides.retain(|o| o.field.as_ref() != Some(&name));
            super::check::forget(self, &name);
            let filters = self.filters.len();
            self.filters.retain(|f| f.field != name && f.to.as_ref() != Some(&name));
            if self.filters.len() < filters {
                super::matching::settle(self);
            }
        }
    }

    /// The schedule within it changed by `f`, as a schedule of its own.
    pub(crate) fn within(&mut self, f: impl FnOnce(&mut Schedule)) {
        let Some(e) = &mut self.embed else { return };
        let mut sc = Schedule {
            of: e.of.clone(),
            fields: std::mem::take(&mut e.fields),
            filters: std::mem::take(&mut e.filters),
            sort: std::mem::take(&mut e.sort),
            ..Schedule::default()
        };
        f(&mut sc);
        (e.fields, e.filters, e.sort) = (sc.fields, sc.filters, sc.sort);
    }

    /// Project parameter `from`, of `categories`, now `to`. A multi-category schedule reads Mark and Comments by the names they have at first,
    /// whatever the project calls them, so it keeps them.
    pub(crate) fn rename_parameter(&mut self, from: &str, to: &str, categories: &[String]) {
        self.within(|sc| sc.rename_parameter(from, to, categories));
        let of = self.category().to_string();
        let own = categories.contains(&of);
        self.rename_field(from, to, &|source| source.map_or(own, |s| s.reads(&of, categories)));
    }
}

/// `name` with its source and its field each put through `word`.
pub fn said(name: &str, word: impl Fn(&str) -> String) -> String {
    match split(name) {
        Some((source, field)) => format!("{}: {}", word(source.label()), word(field)),
        None => word(name),
    }
}

/// The sources an element of category `cat` has.
pub fn of(cat: &str) -> &'static [Source] {
    match cat {
        "door" | "window" => &[Source::FromRoom, Source::ToRoom, Source::Host, Source::Level, Source::Project, Source::Link],
        "component" => &[Source::Room, Source::Host, Source::Level, Source::Project, Source::Link],
        _ => &[Source::Level, Source::Project, Source::Link],
    }
}

impl Source {
    pub fn label(self) -> &'static str {
        ALL.iter().find(|(s, _)| *s == self).map_or("", |(_, n)| n)
    }

    /// Whether what an element of category `cat` reads from it is of one of `categories`.
    fn reads(self, cat: &str, categories: &[String]) -> bool {
        let of = match self {
            Source::Room | Source::FromRoom | Source::ToRoom => "room",
            Source::Host if matches!(cat, "door" | "window") => "wall",
            // A wall, a floor or a roof: the fields of a multi-category schedule, which keep their names.
            Source::Host => return false,
            Source::Level => "level",
            Source::Project => crate::project_info::CATEGORY,
            // Its name alone.
            Source::Link => return false,
        };
        categories.iter().any(|c| c == of)
    }

    /// The fields it gives an element of category `cat`, and what each holds.
    pub fn fields(self, m: &Model, cat: &str) -> Vec<(String, Kind)> {
        let of = match self {
            Source::Room | Source::FromRoom | Source::ToRoom => "room",
            Source::Host if matches!(cat, "door" | "window") => "wall",
            Source::Host => MULTI,
            Source::Level => "level",
            Source::Project => return project_fields(m),
            Source::Link => return vec![("Name".to_string(), Kind::Text)],
        };
        fields(m, of)
    }
}

/// The project's name, its information and its values of the project's parameters.
fn project_fields(m: &Model) -> Vec<(String, Kind)> {
    let own = crate::project_info::FIELDS.iter().map(|(_, n)| (n.to_string(), Kind::Text));
    let more = m.parameters.iter().filter(|(_, p)| p.categories.iter().any(|c| c == crate::project_info::CATEGORY));
    std::iter::once((PROJECT_NAME.to_string(), Kind::Text)).chain(own).chain(more.map(|(n, p)| (n.clone(), super::held(p.kind)))).collect()
}

const PROJECT_NAME: &str = "Project Name";

/// What field `name` holds in a schedule of `cat` where it is read from a source `cat` has; none where it isn't.
pub(super) fn kind(m: &Model, cat: &str, name: &str) -> Option<Kind> {
    let (source, field) = split(name)?;
    if !of(cat).contains(&source) {
        return None;
    }
    source.fields(m, cat).into_iter().find(|(n, _)| n == field).map(|(_, k)| k)
}

/// `available`, a category's fields, with those of `names` that its elements' sources give.
pub(super) fn with(
    m: &Model,
    cat: &str,
    mut available: Vec<(String, Kind)>,
    names: impl IntoIterator<Item = String>,
) -> Vec<(String, Kind)> {
    for n in names {
        if !available.iter().any(|(a, _)| *a == n)
            && let Some(k) = kind(m, cat, &n)
        {
            available.push((n, k));
        }
    }
    available
}

/// Every field an element of category `cat` can be scheduled, filtered and sorted by: its category's, then each source's.
pub fn all(m: &Model, cat: &str) -> Vec<(String, Kind)> {
    let more = of(cat).iter().flat_map(|s| s.fields(m, cat).into_iter().map(|(n, k)| (format!("{}: {n}", s.label()), k)));
    let mut out = fields(m, cat);
    if !out.iter().any(|(n, _)| n == super::ROW_NUMBER) {
        out.push((super::ROW_NUMBER.to_string(), Kind::Number));
    }
    out.into_iter().chain(more).collect()
}

/// How far off the wall's faces an opening's rooms are looked for, mm.
const PAST: f64 = 10.0;

/// The room at the opening's side: where it opens to, or the one behind it.
pub(super) fn beside(m: &Model, rooms: &Rooms, o: &Opening, to: bool) -> Option<Id> {
    let w = m.wall(o.host)?;
    let thick = m.types.wall.get(&w.type_name).map_or(0.0, |t| t.thickness);
    // It opens to the wall's left, unless it is turned round; `swap_rooms` says the two the other way.
    let left = to != (o.flip_facing != o.swap_rooms);
    let off = thick / 2.0 + PAST;
    let P2(x, y) = crate::walls::Axis::of(w).at(o.offset, if left { off } else { -off });
    if !(x.is_finite() && y.is_finite()) {
        return None;
    }
    rooms.room_at(w.level, P2(x, y))
}

/// What says an element's fields of what it belongs to.
pub(super) trait Above {
    /// `source`'s field `name`, of element `e`, whose JSON is `json`; `null` where it has no such source.
    fn value(&self, e: &Element, json: &Value, source: Source, name: &str) -> Value;
}

/// What the elements a schedule lists belong to, and the values read of it so far.
pub(super) struct Belongs<'a, 'r> {
    m: &'a Model,
    rooms: &'a Rooms<'r>,
    read: RefCell<BTreeMap<(Id, String), Value>>,
}

impl Above for Belongs<'_, '_> {
    fn value(&self, e: &Element, json: &Value, source: Source, name: &str) -> Value {
        if source == Source::Project {
            return self.project(name);
        }
        if source == Source::Link {
            return json.get("link").filter(|_| name == "Name").cloned().unwrap_or(Value::Null);
        }
        let at = |key: &str| {
            let g = json.get(key).and_then(|g| serde_json::from_value::<Guid>(g.clone()).ok())?;
            self.m.elements.id(g)
        };
        let id = match (source, e) {
            (Source::Room, _) => at("room"),
            (Source::FromRoom | Source::ToRoom, Element::Door(o) | Element::Window(o)) => {
                beside(self.m, self.rooms, o, source == Source::ToRoom)
            }
            (Source::Host, _) => at("host").or_else(|| at("host_element")),
            (Source::Level, _) => at("level"),
            _ => None,
        };
        let Some(id) = id else { return Value::Null };
        if let Some(v) = self.read.borrow().get(&(id, name.to_string())) {
            return v.clone();
        }
        let v = self.of(id, name, if source == Source::Host && !matches!(e, Element::Door(_) | Element::Window(_)) { MULTI } else { "" });
        self.read.borrow_mut().insert((id, name.to_string()), v.clone());
        v
    }
}

impl<'a, 'r> Belongs<'a, 'r> {
    pub(super) fn new(m: &'a Model, rooms: &'a Rooms<'r>) -> Belongs<'a, 'r> {
        Belongs { m, rooms, read: RefCell::default() }
    }

    /// Element `id`'s own field `name`, as a schedule of `cat` has it, or of its own category.
    fn of(&self, id: Id, name: &str, cat: &str) -> Value {
        let Some(e) = self.m.elements.get(id) else { return Value::Null };
        let parts = Parts { told: false, quantities: measured(name), finishes: of_finishes(std::iter::once(name)), shape: false };
        // Only its category's fields: what it belongs to in turn is not followed further.
        let cat = if cat.is_empty() { self.m.filed_category(e) } else { cat };
        let json = element_facts_of(self.m, id, self.rooms, parts);
        let by = Reckoning::default();
        Row { m: self.m, e, cat, json, by: &by, belongs: self, done: BTreeMap::new() }.field_of(cat, name, true)
    }

    fn project(&self, name: &str) -> Value {
        project_value(self.m, name)
    }
}

/// Field `name` of the project itself: its name, its information or its value of a parameter.
pub(super) fn project_value(m: &Model, name: &str) -> Value {
    let text = |s: &str| if s.is_empty() { Value::Null } else { Value::String(s.to_string()) };
    if name == PROJECT_NAME {
        return text(&m.name);
    }
    let Some((_, info)) = m.project_info() else { return Value::Null };
    match crate::project_info::FIELDS.iter().find(|(_, n)| *n == name) {
        Some((key, _)) => info.get(key).map_or(Value::Null, text),
        None => info.params.get(name).cloned().unwrap_or(Value::Null),
    }
}

/// Where nothing is asked of what an element belongs to.
pub(super) struct Nothing;

impl Above for Nothing {
    fn value(&self, _: &Element, _: &Value, _: Source, _: &str) -> Value {
        Value::Null
    }
}
