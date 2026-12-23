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
    if m.library.by_guid(GUID).is_some() || m.parameters.contains_key(KEYNOTE) || m.parameters.len() >= crate::model::MAX_PROJECT_PARAMETERS
    {
        return Ok(());
    }
    let mut categories: Vec<String> =
        crate::type_mark::CATEGORIES.iter().chain([&crate::materials::CATEGORY]).map(ToString::to_string).collect();
    categories.sort();
    let p = ProjectParameter {
        kind: ParameterKind::Key,
        table: Some(name.into()),
        categories,
        description: m.language.word(msg!("The number of the note in the project's keynotes that says what this is")).into(),
        group: crate::family::Under::read("Identity Data"),
        scope: Scope::Type,
        ..ProjectParameter::default()
    };
    m.parameters.insert(KEYNOTE.into(), p);
    if key_tables::check(m).is_err() {
        m.parameters.remove(KEYNOTE);
        return Ok(());
    }
    let id = m.fresh_library_id();
    m.library.insert(id, Entry { kind: LibKind::Parameter, name: KEYNOTE.into(), guid: GUID })
}

/// The kind of a tag type for keynotes. It fits a tag of any element, or of a layer or a trim of one.
pub const KIND: &str = "keynote";
/// The field of a keynote tag that says the number.
pub const NUMBER: &str = "Number";
/// A tag's whole note is in lines no wider than this at first, mm on paper.
pub const WIDTH: f64 = 45.0;

/// What a thing has its keynote from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum From {
    Type,
    Material,
    /// None: the tag names the number itself, a note on a place.
    Place,
}

impl From {
    pub fn name(self) -> &'static str {
        match self {
            From::Type => "type",
            From::Material => "material",
            From::Place => "place",
        }
    }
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
            return Some((key, From::Type));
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
