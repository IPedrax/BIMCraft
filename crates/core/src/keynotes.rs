//! Keynotes: numbers on a drawing that a list explains. The list is a key table like any other ([`key_tables`]), called
//! `Keynotes`: each row's key is the number, its `Text` the note. Its first import or its first row makes, beside it, the type parameter
//! `Keynote` that picks from it, for every category with types and for materials, under a GUID that is the same in every
//! project. From then on it is a parameter as any other: the project may rename it, or take it away.

use std::collections::BTreeMap;

use bimcraft_i18n::msg;
use serde::{Deserialize, Serialize};

use crate::family::Align;
use crate::geom::P2;
use crate::key_tables::{self, Column, KeyTable};
use crate::library::{Entry, Kind as LibKind};
use crate::model::{Element, Guid, Id, Model, ParameterKind, ProjectParameter, Scope, Tag};
use crate::parameters::value_of;
use crate::schedule::Kind;
use crate::tag_types::{TagShape, TagType, part};

/// The list: a key table of this name.
pub const TABLE: &str = "Keynotes";
/// Its column of notes.
pub const TEXT: &str = "Text";
/// What a type or a material picks from it by, until the project renames it.
pub const KEYNOTE: &str = "Keynote";
/// The parameter's GUID in every project.
pub const GUID: Guid = Guid::from_u128(0x84c7_1f0b_5e29_4d63_9a18_7be0_42d5_c136);

/// The parameter keynotes are picked by, and what it is called: the one of the GUID, else a pick of the first name.
pub fn parameter(m: &Model) -> Option<(&str, &ProjectParameter)> {
    let name = m.library.by_guid(GUID).filter(|(_, e)| e.kind == LibKind::Parameter).map_or(KEYNOTE, |(_, e)| e.name.as_str());
    m.parameters.get_key_value(name).filter(|(_, p)| p.kind == ParameterKind::Key).map(|(n, p)| (n.as_str(), p))
}

/// The column of notes.
pub(crate) fn text() -> Column {
    Column { name: TEXT.into(), kind: ParameterKind::Text }
}

/// Key table `name` has just been made: where it is the list of keynotes, its `Text` column and the parameter that picks from it are
/// made with it. A project with a `Keynote` of its own keeps that one alone, and so does one where the new fields would take
/// another's name.
pub(crate) fn made(m: &mut Model, name: &str) -> Result<(), String> {
    if name != TABLE {
        return Ok(());
    }
    if let Some(t) = m.key_tables.get_mut(name).filter(|t| t.columns.is_empty()) {
        t.columns.push(text());
    }
    // A project from before there were tag types for them has some to say them by.
    if !m.tag_types.values().any(|t| t.of == KIND) {
        crate::tag_types::keynote_starters(m);
    }
    // One in the way is the project's own; the list goes on without a pick, and says so.
    let _ = picked(m, name);
    Ok(())
}

/// The categories whose types keep a keynote, and materials.
fn categories() -> impl Iterator<Item = &'static str> {
    crate::type_mark::CATEGORIES.iter().copied().chain([crate::materials::CATEGORY])
}

/// Why nothing picks from the project's list, and nothing can be made to: another parameter has the name. None while one picks from it,
/// or could: it is made with the next number given.
pub fn in_the_way(m: &Model) -> Option<String> {
    let (table, _) = list(m).filter(|_| parameter(m).is_none())?;
    let name = taken(m)?;
    Some(format!("the project's parameter `{name}` is no pick from `{table}`: rename it, and the next number given makes one that is"))
}

/// The parameter whose name the pick from the list would have, where that is another kind of one.
pub fn taken(m: &Model) -> Option<&str> {
    if parameter(m).is_some() {
        return None;
    }
    let own = m.library.by_guid(GUID).map(|(_, e)| e.name.as_str());
    own.or_else(|| m.parameters.get_key_value(KEYNOTE).map(|(n, _)| n.as_str()))
}

/// The parameter that picks from list `table`, made where the project has none.
fn picked(m: &mut Model, table: &str) -> Result<(), String> {
    if parameter(m).is_some() {
        return Ok(());
    }
    if let Some(why) = in_the_way(m) {
        return Err(why);
    }
    if m.parameters.len() >= crate::model::MAX_PROJECT_PARAMETERS {
        return Err(format!("the project has {} parameters, the most it may: none is left to keep keynotes", m.parameters.len()));
    }
    let mut categories: Vec<String> = categories().map(ToString::to_string).collect();
    categories.sort();
    let p = ProjectParameter {
        kind: ParameterKind::Key,
        table: Some(table.into()),
        categories,
        description: m.language.word(msg!("The number of the note in the project's keynotes that says what this is")).into(),
        group: crate::family::Under::read("Identity Data"),
        scope: Scope::Type,
        ..ProjectParameter::default()
    };
    m.parameters.insert(KEYNOTE.into(), p);
    if let Err(e) = key_tables::check(m) {
        m.parameters.remove(KEYNOTE);
        return Err(format!("no `{KEYNOTE}` can pick from `{table}`: {e}"));
    }
    let id = m.fresh_library_id();
    m.library.insert(id, Entry { kind: LibKind::Parameter, name: KEYNOTE.into(), guid: GUID })
}

/// The column of a list from a text file that says which row a row is under.
const PARENT: &str = "Parent";

/// The headings for `rows` of a text file of keynotes that has none over it, as offices keep theirs: a number, its note and, where any has
/// one, the number it is under. None where the first row is headings: it names a column of `t`, the list so far.
pub(crate) fn unheaded(t: &KeyTable, rows: &[Vec<String>]) -> Option<Vec<String>> {
    let first = rows.iter().find(|r| !r.is_empty())?;
    let names = |x: &String| x.eq_ignore_ascii_case(TEXT) || t.column(x).is_some();
    if first.iter().skip(1).any(names) {
        return None;
    }
    let mut out = vec![NUMBER.to_string(), TEXT.to_string()];
    if rows.iter().any(|r| r.get(2).is_some_and(|x| !x.is_empty())) {
        out.push(PARENT.to_string());
    }
    Some(out)
}

/// The kind of a tag type for keynotes. It fits a tag of any element, or of a layer or a trim of one.
pub const KIND: &str = "keynote";
/// The field of a keynote tag that says the number.
pub const NUMBER: &str = "Number";
/// A tag's whole note is in lines no wider than this at first, mm on paper.
pub const WIDTH: f64 = 45.0;

/// Why what a tag names is given no number.
pub(crate) const NO_KEEPER: &str = "what it names has no type and no material of its own to keep a keynote; give a note on its place: `tag {note, at}`, or, for a tag there is, `here: true`";

/// What a thing has its keynote from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum From {
    /// Its own, where the project keeps the parameter on elements.
    Element,
    Type,
    Material,
    /// None: the tag names the number itself, a note on a place.
    Place,
}

impl From {
    pub fn name(self) -> &'static str {
        match self {
            From::Element => "element",
            From::Type => "type",
            From::Material => "material",
            From::Place => "place",
        }
    }
}

/// What keeps the number a tag says: one of these, changed, changes it in every tag of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Keeper {
    Element(Id),
    /// A type: its entry in the library, its category and what it is called.
    Type(Guid, String, String),
    Material(String),
    /// The tag itself, a note on a place.
    Place,
}

/// A note on a place: number `key` of the list, and the point it is of, in its view (along its line and up, in a section).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Note {
    pub key: String,
    pub at: P2,
}

/// The notes on places, each with its element's id.
pub(crate) fn on_places(m: &Model) -> impl Iterator<Item = (Id, &Note)> {
    m.elements.iter().filter_map(|(id, e)| match e {
        Element::Tag(Tag { note: Some(note), .. }) => Some((*id, note)),
        _ => None,
    })
}

/// Whether the notes on places pick from table `table`.
pub(crate) fn listed_in(m: &Model, table: &str) -> bool {
    list(m).is_some_and(|(name, _)| name == table)
}

/// The list keynotes are picked from; none while the project has none.
pub fn list(m: &Model) -> Option<(&String, &KeyTable)> {
    let name = parameter(m).and_then(|(_, p)| p.table.as_deref()).unwrap_or(TABLE);
    m.key_tables.get_key_value(name)
}

/// The fields a keynote tag may say: its number, and each column of the list. `Text` is one before there is a list to have it.
pub(crate) fn fields(m: &Model) -> Vec<(String, Kind)> {
    let mut out = vec![(NUMBER.to_string(), Kind::Text), (TEXT.to_string(), Kind::Text)];
    for c in list(m).map_or(&[][..], |(_, t)| &t.columns) {
        match out.iter_mut().find(|(n, _)| *n == c.name) {
            Some((n, kind)) if n != NUMBER => *kind = crate::schedule::held(c.kind),
            Some(_) => {}
            None => out.push((c.name.clone(), crate::schedule::held(c.kind))),
        }
    }
    out
}

/// What number `key` of the list reads as in `view`. Every drawing of one asks here, so that a view may come to number its own.
pub fn label(_m: &Model, _view: Option<Guid>, key: &str) -> String {
    key.to_string()
}

/// What keynote tags say of the list's columns `to` renames, by their new names.
pub(crate) fn columns_renamed(m: &mut Model, to: &BTreeMap<String, String>) {
    for p in m.tag_types.values_mut().filter(|t| t.of == KIND).flat_map(|t| &mut t.parts).filter(|p| p.parameter != NUMBER) {
        if let Some(new) = to.get(&p.parameter) {
            p.parameter.clone_from(new);
        }
    }
}

/// A tag type for keynotes that says column `column` of the list; none of `Text`, which one may say of a list without it.
pub(crate) fn reader<'a>(m: &'a Model, column: &str) -> Option<&'a String> {
    m.tag_types.iter().find(|(_, t)| t.of == KIND && column != TEXT && column != NUMBER && t.reads(column)).map(|(n, _)| n)
}

/// A type of tags that say their number and its note, in lines from the left.
pub(crate) fn with_text() -> TagType {
    let parts = vec![part(NUMBER), part(TEXT)];
    TagType { parts, shape: TagShape::None, align: Align::Left, width: Some(WIDTH), ..TagType::new(KIND) }
}

impl Model {
    /// Whether tag `t` is a keynote's.
    pub fn tags_keynote(&self, t: &Tag) -> bool {
        self.tag_type(t).is_some_and(|ty| ty.of == KIND)
    }

    /// Whether tag `t` is a note on what it points at, a material's or a keynote's, not the tag its element has of its own.
    pub fn tags_note(&self, t: &Tag) -> bool {
        self.tags_material(t) || self.tags_keynote(t)
    }

    /// The number keynote tag `t` is of and what has it: a layer's or a trim's its material; an element's its type, else its
    /// material; a place's the tag itself. None where none has one.
    pub fn tagged_keynote<'a>(&'a self, t: &'a Tag) -> Option<(&'a str, From)> {
        if let Some(note) = &t.note {
            return Some((&note.key, From::Place));
        }
        let (pick, p) = parameter(self)?;
        let of_type = || value_of(self, self.elements.get(t.host).filter(|_| t.part.is_none())?, pick, p)?.as_str();
        if let Some(key) = of_type() {
            return Some((key, if p.scope == Scope::Type { From::Type } else { From::Element }));
        }
        let (material, _) = self.tagged_material(t)?;
        Some((self.materials.get(&material)?.parameters.get(pick)?.as_str()?, From::Material))
    }

    /// `tag`, a new keynote's of its host, or, where told, of its `layer` or what is at `at` of plan, section or elevation `shown`: the
    /// layer or the trim there, else the host itself. Or why there is nothing there.
    pub fn keynote_tag(&self, tag: Tag, shown: Guid, at: Option<P2>, layer: Option<Guid>) -> Result<Tag, String> {
        let id = self.elements.id(tag.host).ok_or("what it names doesn't exist")?;
        let (part, at) = match (layer, at) {
            (Some(layer), at) => (Some(layer), at),
            (None, Some(_)) => self.part_meant(&tag, id, shown, at)?,
            (None, None) => (None, None),
        };
        let mut tag = Tag { part, ..tag };
        let anchor = self.tag_anchor(&tag).ok_or_else(|| format!("element {id} has no place in this view"))?;
        if let Some(at) = at {
            let settled = |p: P2| P2((p.0 * 1e3).round() / 1e3, (p.1 * 1e3).round() / 1e3);
            tag.leader_end = Some(at - anchor);
            tag.leader_end = Some(settled(self.tag_end(&tag, anchor) - anchor));
        }
        Ok(tag)
    }

    /// What is wrong with `note`, which tag `t` is: it is of the view it is in, says a number of the list, and has a type to say it by.
    pub(crate) fn check_place_note(&self, t: &Tag, note: &Note) -> Result<(), String> {
        if t.view != Some(t.host) {
            return Err("a note on a place names no element: its `host` is the view it is in, as its `view` is".into());
        }
        if self.vertical_view(t.host) {
            if t.ceiling {
                return Err("a section or an elevation has no ceiling plan to put it in".into());
            }
        } else if self.plan_level(t.host).is_none() {
            return Err(format!("{} is not a plan, a section or an elevation, or a detail of one", self.shown(t.host)));
        }
        if t.part.is_some() || t.by_view {
            return Err("a note on a place is of no layer, and no view places it by itself".into());
        }
        if !self.tags_keynote(t) {
            return Err("a note on a place needs a tag type for keynotes".into());
        }
        crate::model::point("`note`", note.at)?;
        match list(self) {
            Some((_, rows)) if rows.rows.contains_key(&note.key) => Ok(()),
            _ => Err(self.no_number(&note.key)),
        }
    }

    /// Why `key` is no number of the list, with the first that are.
    pub(crate) fn no_number(&self, key: &str) -> String {
        let key: String = key.chars().take(80).collect();
        let Some((name, rows)) = list(self) else {
            return format!("there's no keynote `{key}`: the project has no list; `key_table {{name: \"{TABLE}\", rows}}` makes one");
        };
        let there: Vec<&str> = rows.in_order().into_iter().take(30).map(|(k, _)| k.as_str()).collect();
        let more = rows.rows.len().saturating_sub(there.len());
        let more = if more > 0 { format!(" and {more} more") } else { String::new() };
        format!("there's no keynote `{key}` in table `{name}`; there are: {}{more}", there.join(", "))
    }

    /// What keeps the number keynote tag `t` says, or would keep it where there is none yet: its type first, a layer's or a trim's its
    /// material. None where nothing can: an element of no type and of no one material, or a project whose `Keynote` is not for it.
    /// An element's is its type's though it reads its material's meanwhile: to number the wall is not to number its brick everywhere.
    pub fn keynote_keeper(&self, t: &Tag) -> Option<Keeper> {
        if t.note.is_some() {
            return Some(Keeper::Place);
        }
        // Where nothing picks from the list yet, the one the next number makes.
        let p = parameter(self).map(|(_, p)| p);
        if p.is_none() && taken(self).is_some() {
            return None;
        }
        let of = |c: &str| p.map_or_else(|| categories().any(|k| k == c), |p| p.categories.iter().any(|k| k == c));
        let material = || self.tagged_material(t).map(|(name, _)| Keeper::Material(name)).filter(|_| of(crate::materials::CATEGORY));
        if t.part.is_some() {
            return material();
        }
        let e = self.elements.get(t.host)?;
        let own = match p.map_or(Scope::Type, |p| p.scope) {
            _ if !of(e.category()) => None,
            Scope::Instance => self.elements.id(t.host).map(Keeper::Element),
            Scope::Type => crate::parameters::type_entry(e)
                .and_then(|(kind, name)| Some(Keeper::Type(self.library.guid(&kind, &name)?, e.category().to_string(), name))),
        };
        own.or_else(material)
    }

    /// The keynote tags whose number `keeper` keeps.
    pub fn keynotes_kept_by(&self, keeper: &Keeper) -> usize {
        let of = |e: &Element| matches!(e, Element::Tag(t) if self.tags_keynote(t) && self.keynote_keeper(t).as_ref() == Some(keeper));
        self.elements.values().filter(|e| of(e)).count()
    }

    /// Tag `t` as a note on the place its leader ends at, saying `key` there alone, its words where they were.
    pub fn keynote_here(&self, t: &Tag, key: &str) -> Option<Tag> {
        let (anchor, head) = self.tag_head(t)?;
        let view = t.view.or_else(|| self.elements.get(t.host).and_then(|e| self.level_of(e)))?;
        let at = crate::geom::micron(self.tag_end(t, anchor));
        let from = |p: P2| crate::geom::micron(p - at);
        Some(Tag {
            host: view,
            view: Some(view),
            part: None,
            note: Some(Note { key: key.to_string(), at }),
            offset: t.offset.map(|_| from(head)),
            leader_bend: t.leader_bend.map(|b| from(anchor + b)),
            leader_end: None,
            by_view: false,
            ..t.clone()
        })
    }

    /// Give number `key` to what keeps tag `t`'s, for every tag of it. What it is, or why there is none.
    pub(crate) fn give_keynote(&mut self, t: &Tag, key: &str) -> Result<Keeper, String> {
        if !list(self).is_some_and(|(_, rows)| rows.rows.contains_key(key)) {
            return Err(self.no_number(key));
        }
        if let Some(table) = list(self).map(|(n, _)| n.clone()) {
            picked(self, &table)?;
        }
        let keeper = self.keynote_keeper(t).ok_or(NO_KEEPER)?;
        let pick = parameter(self).map(|(n, _)| n.to_string());
        let (Some(pick), key) = (pick, serde_json::Value::String(key.to_string())) else {
            return Err("the project has no `Keynote` that picks from its list".into());
        };
        match &keeper {
            Keeper::Element(id) => {
                let params = self.elements.get_mut(*id).and_then(Element::params_mut).ok_or("it holds no parameters")?;
                params.insert(pick, key);
            }
            Keeper::Type(guid, ..) => {
                let p = self.parameters.get_mut(&pick).ok_or("the project has no such parameter")?;
                p.type_values.insert(*guid, key);
            }
            Keeper::Material(name) => {
                let x = self.materials.get_mut(name).ok_or_else(|| format!("there's no material `{name}`"))?;
                x.parameters.insert(pick, key);
            }
            // Its own is changed on the tag.
            Keeper::Place => {}
        }
        Ok(keeper)
    }

    /// Field `name` of keynote tag `t`; none where it has no number, or its row says nothing there.
    pub(crate) fn keynote_field(&self, t: &Tag, name: &str) -> Option<String> {
        let (key, _) = self.tagged_keynote(t)?;
        if name == NUMBER {
            return Some(label(self, t.view, key));
        }
        let (_, list) = list(self)?;
        let (c, v) = (list.column(name)?, list.rows.get(key)?.values.get(name)?);
        Some(crate::schedule::shown_to(self.units, self.decimals, crate::schedule::held(c.kind), v)).filter(|v| !v.trim().is_empty())
    }
}
