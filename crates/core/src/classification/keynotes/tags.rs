//! Keynotes on drawings: tags that say the number of a layer's material, of an element's type or of a place, and its words. The list
//! is the project's keynote table ([`super`]) and nothing else: a type or a material holds its number and its words in the two
//! parameters the table fills, a material's by its GUID as a type's is, and a note on a place holds both itself. A tag prints what is
//! held, so a number the list has lost still says its words; the list is asked when something is written.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::KEYNOTE;
use crate::classification::{Binding, Classification, Form, Item, MAX_CODE, Table, parameter_guid};
use crate::engine::Session;
use crate::family::Align;
use crate::geom::P2;
use crate::library::Kind as LibKind;
use crate::materials::CATEGORY as MATERIAL;
use crate::model::{Element, Guid, Id, MAX_TEXT, Model, ProjectParameter, Scope, Tag};
use crate::parameters::type_entry;
use crate::schedule::Kind;
use crate::tag_types::{TagShape, TagType, part};

/// The kind of a tag type for keynotes. It fits a tag of any element, or of a layer or a trim of one.
pub const KIND: &str = KEYNOTE;
/// What a keynote tag says, named as the parameters the list fills are at first: the number, and its words.
pub const NUMBER: &str = "Keynote Number";
pub const TITLE: &str = "Keynote Title";
/// A tag's whole note is in lines no wider than this at first, mm on paper.
pub const WIDTH: f64 = 45.0;

/// The project's list: of its keynote tables, by name, the first that fills a parameter, else the first.
pub fn list(m: &Model) -> Option<(&String, &Table)> {
    let c = &m.classification;
    let mut of = c.tables.iter().filter(|(_, t)| t.system == KEYNOTE);
    of.clone().find(|(n, _)| c.bindings.iter().any(|b| fills(m, b, n))).or_else(|| of.next())
}

/// Whether `b` fills a parameter there is with the numbers of table `table`.
fn fills(m: &Model, b: &Binding, table: &str) -> bool {
    b.table == table && b.form == Form::Code && m.parameters.contains_key(&b.parameter)
}

/// The names of the parameters that hold a keynote's number and its words: those the list fills, else, with the list gone, those of
/// the GUIDs they have in every project.
fn names(m: &Model) -> Option<(&str, Option<&str>)> {
    let bound = list(m).and_then(|(n, _)| m.classification.bindings.iter().find(|b| fills(m, b, n)));
    if let Some(b) = bound {
        return Some((&b.parameter, b.title.as_deref()));
    }
    let named = |name: &str| {
        let (_, e) = m.library.by_guid(parameter_guid(name)).filter(|(_, e)| e.kind == LibKind::Parameter)?;
        m.parameters.get_key_value(&e.name).map(|(n, _)| n.as_str())
    };
    Some((named(NUMBER)?, named(TITLE)))
}

/// The parameter that holds a keynote's number, and what it is called.
pub fn parameter(m: &Model) -> Option<(&str, &ProjectParameter)> {
    let (number, _) = names(m)?;
    m.parameters.get_key_value(number).map(|(n, p)| (n.as_str(), p))
}

/// Whether parameter `name`, which is `p`, is one a keynote is held in: a type's that materials hold too, by their own GUIDs.
pub(crate) fn of_notes(m: &Model, name: &str, p: &ProjectParameter) -> bool {
    let own = m.library.guid(&LibKind::Parameter, name);
    own.into_iter().chain(p.same_as.iter().copied()).any(is_guid)
}

/// Whether `g` is the GUID of one of the two parameters.
pub(crate) fn is_guid(g: Guid) -> bool {
    [NUMBER, TITLE].iter().any(|n| parameter_guid(n) == g)
}

/// The parameter in the way of the ones that hold keynotes, one of their name; none where there are those, or can be.
pub fn in_the_way(m: &Model) -> Option<String> {
    if parameter(m).is_some() {
        return None;
    }
    let (definitions, _) = made(None).ok()?;
    let choices = crate::parameters::Choices::default();
    crate::parameters::plan(m, &definitions, &choices).into_iter().find(|r| r.status == "conflict").map(|r| r.here)
}

/// Why no number can be given while parameter `name` is [`in_the_way`].
pub(crate) fn why_not(name: &str) -> String {
    format!("the project's parameter `{name}` is no keynote's: rename it, and the next number given makes one that is")
}

/// What the keynote table's parameters are made as, and what binds them to `table`.
fn made(table: Option<&str>) -> Result<(Vec<crate::parameters::Definition>, Vec<Binding>), String> {
    let mut plan = crate::classification::plan(&crate::classification::Ask { system: KEYNOTE.into(), ..Default::default() })?;
    if let Some(table) = table {
        plan.bindings.iter_mut().for_each(|b| b.table = table.to_string());
    }
    Ok((plan.definitions, plan.bindings))
}

/// The project made ready to give a number of its list: the parameters that hold it, those of a project from before materials held
/// one put on materials too, and types of tags that say it.
pub(crate) fn ready(s: &mut Session) -> Result<(), String> {
    let Some(table) = list(&s.model).map(|(n, _)| n.clone()) else { return Ok(()) };
    if !s.model.classification.bindings.iter().any(|b| fills(&s.model, b, &table)) {
        if let Some(name) = in_the_way(&s.model) {
            return Err(why_not(&name));
        }
        crate::classification::make_parameters(s, &json!({"system": KEYNOTE}))?;
        let (_, bindings) = made(Some(&table))?;
        let Classification { bindings: held, .. } = &mut s.model_mut().classification;
        held.retain(|x| !bindings.iter().any(|b| b.parameter == x.parameter));
        held.extend(bindings);
    }
    let Some((number, title)) = names(&s.model).map(|(n, t)| (n.to_string(), t.map(String::from))) else { return Ok(()) };
    let short: Vec<String> = [Some(number), title]
        .into_iter()
        .flatten()
        .filter(|n| s.model.parameters.get(n).is_some_and(|p| !p.categories.iter().any(|c| c == MATERIAL) && of_notes(&s.model, n, p)))
        .collect();
    let starters = !s.model.tag_types.values().any(|t| t.of == KIND);
    if short.is_empty() && !starters {
        return Ok(());
    }
    let m = s.model_mut();
    for p in short.iter().filter_map(|n| Some(m.parameters.get(n)?.clone()).map(|p| (n, p))).collect::<Vec<_>>() {
        let (name, mut p) = p;
        p.categories.push(MATERIAL.to_string());
        p.categories.sort();
        m.parameters.insert(name.clone(), p);
    }
    if starters {
        crate::tag_types::keynote_starters(m);
    }
    Ok(())
}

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

/// A note on a place: number `key` of the list and its words, kept as they were should the list lose it, and the point it is of, in its
/// view (along its line and up, in a section).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Note {
    pub key: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    pub at: P2,
}

/// What a keynote tag says, and what has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Told<'a> {
    pub number: &'a str,
    pub title: Option<&'a str>,
    pub from: From,
}

/// The fields a keynote tag may say.
pub fn fields() -> Vec<(String, Kind)> {
    [NUMBER, TITLE].map(|n| (n.to_string(), Kind::Text)).into()
}

/// A type of tags that say their number and its words, in lines from the left.
pub(crate) fn with_text() -> TagType {
    let parts = vec![part(NUMBER), part(TITLE)];
    TagType { parts, shape: TagShape::None, align: Align::Left, width: Some(WIDTH), ..TagType::new(KIND) }
}

/// An element, the values it holds now and its note.
type Change = (Id, Vec<(String, Value)>, Option<Note>);

/// What follows in the rest of the project when the rows of table `name` change: what holds a number `was` renames holds the new one, and
/// the words beside each number are the row's. A number the table has no more keeps its words.
pub(in crate::classification) fn follow(m: &mut Model, name: &str, was: &BTreeMap<String, String>) {
    let Some(table) = m.classification.tables.get(name) else { return };
    let titles: BTreeMap<String, String> = table.items.iter().map(|i| (i.code.clone(), i.title.clone())).collect();
    let bindings: Vec<Binding> = m.classification.bindings.iter().filter(|b| b.table == name).cloned().collect();
    let notes = list(m).is_some_and(|(n, _)| n == name);
    // A number held, as it is now, and its words where it has a row.
    let now = |code: &str| {
        let new = was.get(code).map_or(code, String::as_str);
        (new.to_string(), titles.get(new).cloned())
    };
    // What is held under `b`'s parameters where that is not what it is now.
    let held = |b: &Binding, number: Option<&Value>, title: Option<&Value>| -> Option<Vec<(String, Value)>> {
        let said = number?.as_str()?;
        let (code, words) = match b.form {
            Form::Code => now(said),
            Form::CodeTitle => now(said.split_once(':').map_or(said, |(c, _)| c).trim()),
        };
        let mut out = Vec::new();
        let written = match (b.form, &words) {
            (Form::Code, _) => code,
            (Form::CodeTitle, Some(t)) => format!("{code}: {t}").chars().take(MAX_TEXT).collect(),
            (Form::CodeTitle, None) => said.to_string(),
        };
        if written != said {
            out.push((b.parameter.clone(), Value::String(written)));
        }
        if let (Some(p), Some(words)) = (&b.title, words)
            && title.and_then(Value::as_str) != Some(&words)
        {
            out.push((p.clone(), Value::String(words)));
        }
        (!out.is_empty()).then_some(out)
    };
    let own = |params: &BTreeMap<String, Value>| -> Vec<(String, Value)> {
        bindings.iter().filter_map(|b| held(b, params.get(&b.parameter), b.title.as_ref().and_then(|t| params.get(t)))).flatten().collect()
    };
    for b in &bindings {
        let Some(p) = m.parameters.get(&b.parameter) else { continue };
        let of = b.title.as_ref().and_then(|t| m.parameters.get(t));
        let typed: Vec<(Guid, Vec<(String, Value)>)> =
            p.type_values.iter().filter_map(|(g, v)| Some((*g, held(b, Some(v), of.and_then(|q| q.type_values.get(g)))?))).collect();
        for (g, values) in typed {
            for (name, v) in values {
                if let Some(q) = m.parameters.get_mut(&name) {
                    q.type_values.insert(g, v);
                }
            }
        }
    }
    let placed = |n: &Note| -> Option<Note> {
        let (key, words) = now(&n.key);
        let new = Note { key, title: words.unwrap_or_else(|| n.title.clone()), at: n.at };
        (new != *n).then_some(new)
    };
    let changed: Vec<Change> = m
        .elements
        .iter()
        .map(|(id, e)| {
            let note = match e {
                Element::Tag(Tag { note: Some(n), .. }) if notes => placed(n),
                _ => None,
            };
            (*id, e.params().map(own).unwrap_or_default(), note)
        })
        .filter(|(_, values, note)| !values.is_empty() || note.is_some())
        .collect();
    let put = |e: &mut Element, values: Vec<(String, Value)>, note: Option<Note>| {
        if let Some(params) = e.params_mut().filter(|_| !values.is_empty()) {
            params.extend(values);
        }
        if let (Element::Tag(t), Some(note)) = (e, note) {
            t.note = Some(note);
        }
    };
    for (id, values, note) in changed {
        if let Some(e) = m.elements.get_mut(id) {
            put(e, values, note);
        }
    }
    // Groups' types hold copies of their members.
    for e in crate::groups::member_elements_mut(m) {
        let values = e.params().map(own).unwrap_or_default();
        let note = match &*e {
            Element::Tag(Tag { note: Some(n), .. }) if notes => placed(n),
            _ => None,
        };
        put(e, values, note);
    }
    let materials: Vec<(String, Vec<(String, Value)>)> =
        m.materials.iter().map(|(n, x)| (n.clone(), own(&x.parameters))).filter(|(_, v)| !v.is_empty()).collect();
    for (n, values) in materials {
        if let Some(x) = m.materials.get_mut(&n) {
            x.parameters.extend(values);
        }
    }
}

/// `values` given to a material by hand, with a keynote's words beside its number where the list has them: what is given is said.
pub(crate) fn with_words(m: &Model, mut values: Vec<(String, Value)>) -> Vec<(String, Value)> {
    let Some((number, Some(title))) = names(m) else { return values };
    if values.iter().any(|(n, _)| n == title) {
        return values;
    }
    let words = match values.iter().find(|(n, _)| n == number).map(|(_, v)| v) {
        Some(Value::String(code)) => m.keynote_row(code).ok().map(|i| Value::String(i.title.clone())),
        Some(_) => Some(Value::Null),
        None => None,
    };
    values.extend(words.map(|w| (title.to_string(), w)));
    values
}

/// How many types, elements, materials and notes on places hold each code of table `name`, one it has or has no more.
pub fn used(m: &Model, name: &str) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    let mut add = |v: &str| *out.entry(v.to_string()).or_insert(0) += 1;
    for b in m.classification.bindings.iter().filter(|b| b.table == name) {
        let types = m.parameters.get(&b.parameter).into_iter().flat_map(|p| p.type_values.values());
        let elements = m.elements.values().filter_map(|e| e.params()?.get(&b.parameter));
        let materials = m.materials.values().filter_map(|x| x.parameters.get(&b.parameter));
        for v in types.chain(elements).chain(materials).filter_map(Value::as_str) {
            add(match b.form {
                Form::Code => v,
                Form::CodeTitle => v.split_once(':').map_or(v, |(c, _)| c.trim()),
            });
        }
    }
    if list(m).is_some_and(|(n, _)| n == name) {
        for e in m.elements.values() {
            if let Element::Tag(Tag { note: Some(n), .. }) = e {
                add(&n.key);
            }
        }
    }
    out
}

/// The materials and the notes on places whose number of `b`'s table that table has no more, each with the number.
pub(in crate::classification) fn lost(m: &Model, b: &Binding) -> Vec<(Value, String)> {
    let Some((_, table)) = list(m).filter(|(n, _)| **n == b.table && names(m).is_some_and(|(p, _)| p == b.parameter)) else {
        return Vec::new();
    };
    let codes: BTreeSet<&str> = table.items.iter().map(|i| i.code.as_str()).collect();
    let materials = m
        .materials
        .keys()
        .filter_map(|n| Some((json!({"material": n}), crate::materials::value(m, n, &b.parameter)?.as_str()?.to_string())));
    let places = m.elements.iter().filter_map(|(id, e)| match e {
        Element::Tag(Tag { note: Some(n), .. }) => Some((json!({"tag": id}), n.key.clone())),
        _ => None,
    });
    materials.chain(places).filter(|(_, code)| !codes.contains(code.as_str())).collect()
}

/// What holds other words beside a code than its row of `b`'s table has: typed over by hand.
pub(in crate::classification) fn differing(m: &Model, b: &Binding) -> Vec<Value> {
    let Some(table) = m.classification.tables.get(&b.table).filter(|_| b.form == Form::Code) else { return Vec::new() };
    let titles: BTreeMap<&str, &str> = table.items.iter().map(|i| (i.code.as_str(), i.title.as_str())).collect();
    let Some((title, number)) = b.title.as_ref().and_then(|t| Some((m.parameters.get(t)?, m.parameters.get(&b.parameter)?))) else {
        return Vec::new();
    };
    let differ = |code: Option<&Value>, said: Option<&Value>| -> Option<Value> {
        let (code, said) = (code?.as_str()?, said.and_then(Value::as_str));
        let row = titles.get(code).copied().filter(|r| Some(*r) != said)?;
        Some(json!({"code": code, "title": said, "table_title": row}))
    };
    let with = |mut v: Value, owner: Value| {
        v["owner"] = owner;
        v
    };
    let typed = number.type_values.iter().filter_map(|(g, v)| {
        let d = differ(Some(v), title.type_values.get(g))?;
        Some(with(d, json!({"type": m.library.by_guid(*g).map(|(_, e)| &e.name), "guid": g})))
    });
    let own = m.elements.iter().filter_map(|(id, e)| {
        let params = e.params()?;
        Some(with(differ(params.get(&b.parameter), b.title.as_ref().and_then(|t| params.get(t)))?, json!({"element": id})))
    });
    typed.chain(own).collect()
}

/// The rows of `from`'s list that `to` holds numbers of and its own has not, brought with the rows above them after an insert, and the
/// words beside every number `to` holds as its list has them.
pub(crate) fn bring(to: &mut Model, from: &Model) {
    let Some((name, table)) = list(from) else { return };
    let mut held: BTreeSet<String> = BTreeSet::new();
    if let Some((_, p)) = parameter(to) {
        held.extend(p.type_values.values().filter_map(Value::as_str).map(String::from));
    }
    let number = parameter(to).filter(|(_, p)| p.scope == Scope::Instance).map(|(n, _)| n);
    for e in to.elements.values() {
        if let Element::Tag(Tag { note: Some(n), .. }) = e {
            held.insert(n.key.clone());
        }
        if let Some(v) = number.and_then(|n| e.params()?.get(n)?.as_str()) {
            held.insert(v.to_string());
        }
    }
    if held.is_empty() {
        return;
    }
    let there: BTreeSet<&str> = list(to).map_or_else(BTreeSet::new, |(_, t)| t.items.iter().map(|i| i.code.as_str()).collect());
    let parents = table.parents();
    let mut take: BTreeSet<usize> = BTreeSet::new();
    for (n, _) in table.items.iter().enumerate().filter(|(_, i)| held.contains(&i.code) && !there.contains(i.code.as_str())) {
        let mut at = Some(n);
        while let Some(n) = at.filter(|n| take.insert(*n)) {
            at = parents.get(n).copied().flatten();
        }
    }
    let rows: Vec<Item> = take.iter().filter_map(|n| table.items.get(*n)).filter(|i| !there.contains(i.code.as_str())).cloned().collect();
    let into = list(to).map(|(n, _)| n.clone());
    let c = &mut to.classification;
    let into = into.unwrap_or_else(|| {
        let free = std::iter::once(name.clone()).chain((2..).map(|i| format!("{name} {i}")));
        free.take(crate::classification::MAX_TABLES + 1).find(|n| !c.tables.contains_key(n)).unwrap_or_else(|| name.clone())
    });
    // A link's rows come as this project's own; into a copy of a link's they are written here, and wait for its sync.
    let was = c.tables.get(&into).cloned().unwrap_or_else(|| Table { items: Vec::new(), link: None, ..table.clone() });
    let held: BTreeSet<Guid> = was.items.iter().map(|i| i.guid).collect();
    let mut now = was.clone();
    now.items.extend(rows.into_iter().map(|i| Item {
        guid: if held.contains(&i.guid) { Guid::default() } else { i.guid },
        change: None,
        ..i
    }));
    crate::classification::keynote_links::track(&was, &mut now);
    c.tables.insert(into.clone(), now);
    // The parameters came in with what holds them; what fills them comes with the list.
    for b in from.classification.bindings.iter().filter(|b| b.table == *name && b.form == Form::Code) {
        let there = |n: &String| to.parameters.contains_key(n);
        if there(&b.parameter) && b.title.as_ref().is_none_or(there) && to.classification.binding(&b.parameter).is_none() {
            to.classification.bindings.push(Binding { table: into.clone(), ..b.clone() });
        }
    }
    follow(to, &into, &BTreeMap::new());
}

/// The keynote legend's rows of the tags: one for each that says the number of a material or of a place, so that a row is of a drawing,
/// as the tag is. A type's or an element's own is that element's row.
pub(super) fn rows(m: &Model) -> Vec<(Id, Value)> {
    let mut out = Vec::new();
    let table = list(m).map(|(_, t)| t);
    let by_code: BTreeMap<&str, usize> =
        table.map_or_else(BTreeMap::new, |t| t.items.iter().enumerate().map(|(n, i)| (i.code.as_str(), n)).collect());
    let mut parents: Option<Vec<Option<usize>>> = None;
    for (&id, e) in &m.elements {
        let Element::Tag(t) = e else { continue };
        let Some(told) = m.tagged_keynote(t).filter(|k| m.tags_keynote(t) && matches!(k.from, From::Material | From::Place)) else {
            continue;
        };
        let n = by_code.get(told.number).copied();
        let item = |n: usize| table.and_then(|t| t.items.get(n));
        let above = parents.get_or_insert_with(|| table.map_or_else(Vec::new, Table::parents));
        let group = n.and_then(|n| above.get(n).copied().flatten()).and_then(item);
        let words = n.and_then(item).map(|i| i.title.as_str()).or(told.title);
        let host = m.elements.get(t.host).filter(|_| t.note.is_none());
        let level =
            host.and_then(|h| m.level_of(h)).map(|l| m.guid(l)).or_else(|| m.plan_level(t.view.unwrap_or(t.host)).map(|l| m.guid(l)));
        let row = json!({
            "id": id, "key": told.number, "text": words, "group": group.map(|i| &i.title), "tagged": true,
            "category": host.map_or("tag", Element::category), "type": host.and_then(type_entry).map(|(_, t)| t),
            "level": level,
        });
        out.push((id, row));
    }
    out
}

/// The tags that say a keynote, each with the element whose row of a legend that is: its host's where it letters the type's or the
/// element's own, in a tag of a type for keynotes, or of any other that has one of the parameters `held` in it, or of none and that its
/// label; its own of a material's or a place's.
pub(super) fn says(m: &Model, held: &BTreeSet<&str>) -> BTreeMap<Id, Id> {
    let says = |id: Id, t: &Tag| -> Option<Id> {
        if m.tags_keynote(t) {
            return match m.tagged_keynote(t)?.from {
                From::Material | From::Place => Some(id),
                From::Type | From::Element => m.elements.id(t.host),
            };
        }
        let letters = match m.tag_type(t) {
            _ if m.tags_material(t) || t.part.is_some() => false,
            Some(ty) => ty.parts.iter().any(|p| held.contains(p.parameter.as_str())),
            None => t.label.as_deref().is_some_and(|l| held.contains(l)),
        };
        m.elements.id(t.host).filter(|_| letters)
    };
    let tags = m.elements.iter().filter_map(|(id, e)| match e {
        Element::Tag(t) => Some((*id, t)),
        _ => None,
    });
    tags.filter_map(|(id, t)| Some((id, says(id, t)?))).collect()
}

impl Model {
    /// Whether tag `t` is a keynote's.
    pub fn tags_keynote(&self, t: &Tag) -> bool {
        self.tag_type(t).is_some_and(|ty| ty.of == KIND)
    }

    /// Whether tag `t` is a note on what it points at, a material's, a keynote's or its framing's, not the tag its element has of its own.
    pub fn tags_note(&self, t: &Tag) -> bool {
        self.tags_material(t) || self.tags_keynote(t) || t.of_framing()
    }

    /// What keynote tag `t` says: of a layer or a trim, its material's; of an element, its type's, else its material's; of a place, the
    /// tag's own. None where none has a number.
    pub fn tagged_keynote<'a>(&'a self, t: &'a Tag) -> Option<Told<'a>> {
        if let Some(n) = &t.note {
            return Some(Told { number: &n.key, title: Some(n.title.as_str()).filter(|t| !t.is_empty()), from: From::Place });
        }
        let (number, title) = names(self)?;
        let p = self.parameters.get(number)?;
        if t.part.is_none()
            && let Some(e) = self.elements.get(t.host)
        {
            let held = |name: &str| crate::parameters::value_of(self, e, name, self.parameters.get(name)?)?.as_str();
            if let Some(number) = held(number).filter(|n| !n.trim().is_empty()) {
                let from = if p.scope == Scope::Type { From::Type } else { From::Element };
                return Some(Told { number, title: title.and_then(held), from });
            }
        }
        let (material, _) = self.tagged_material(t)?;
        let held = |name: &str| crate::materials::value(self, &material, name)?.as_str();
        let number = held(number).filter(|n| !n.trim().is_empty())?;
        Some(Told { number, title: title.and_then(held), from: From::Material })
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
        if note.key.trim().is_empty() || note.key.chars().count() > MAX_CODE || note.title.chars().count() > MAX_TEXT {
            return Err(format!("a note on a place says a number of 1 to {MAX_CODE} characters, and up to {MAX_TEXT} of words"));
        }
        Ok(())
    }

    /// The row of number `key` of the list, or why there is none, with the first that are.
    pub fn keynote_row(&self, key: &str) -> Result<&Item, String> {
        let said: String = key.chars().take(80).collect();
        let Some((name, table)) = list(self) else {
            return Err(format!(
                "there's no keynote `{said}`: the project has no list; `classification_table {{system: \"{KEYNOTE}\", rows | path}}` makes one"
            ));
        };
        table.find(key).ok_or_else(|| {
            let there: Vec<&str> = table.items.iter().take(30).map(|i| i.code.as_str()).collect();
            let more = table.items.len().saturating_sub(there.len());
            let more = if more > 0 { format!(" and {more} more") } else { String::new() };
            format!("there's no keynote `{said}` in table `{name}`; there are: {}{more}", there.join(", "))
        })
    }

    /// `note` with the number and the words its row of the list has; one that says what it `was` stands, though the list lost its row.
    pub(crate) fn settle_note(&self, note: &mut Note, was: Option<&Note>) -> Result<(), String> {
        match self.keynote_row(note.key.trim()) {
            Ok(i) => (note.key, note.title) = (i.code.clone(), i.title.clone()),
            Err(e) => match was.filter(|w| w.key == note.key) {
                Some(w) => note.title.clone_from(&w.title),
                None => return Err(e),
            },
        }
        Ok(())
    }

    /// What keeps the number keynote tag `t` says, or would keep it where there is none yet: its type first, a layer's or a trim's its
    /// material. None where nothing can: an element of no type and of no one material, or a project whose `Keynote` is not for it.
    /// An element's is its type's though it reads its material's meanwhile: to number the wall is not to number its brick everywhere.
    pub fn keynote_keeper(&self, t: &Tag) -> Option<Keeper> {
        if t.note.is_some() {
            return Some(Keeper::Place);
        }
        // Before the parameters are there, as they are made with the first number.
        let p = parameter(self).map(|(_, p)| p);
        if p.is_none() && in_the_way(self).is_some() {
            return None;
        }
        let made = if p.is_none() { made(None).map(|(d, _)| d).unwrap_or_default() } else { Vec::new() };
        let of = |c: &str| {
            let categories = p.map(|p| &p.categories).or_else(|| made.first().map(|d| &d.categories));
            categories.is_some_and(|l| l.iter().any(|k| k == c))
                || c == MATERIAL && parameter(self).is_some_and(|(n, p)| of_notes(self, n, p))
        };
        let material = || self.tagged_material(t).map(|(name, _)| Keeper::Material(name)).filter(|_| of(MATERIAL));
        if t.part.is_some() {
            return material();
        }
        let e = self.elements.get(t.host)?;
        let own = match p.map_or(Scope::Type, |p| p.scope) {
            _ if !of(e.category()) => None,
            Scope::Instance => self.elements.id(t.host).map(Keeper::Element),
            Scope::Type => {
                type_entry(e).and_then(|(kind, name)| Some(Keeper::Type(self.library.guid(&kind, &name)?, e.category().to_string(), name)))
            }
        };
        own.or_else(material)
    }

    /// The keynote tags whose number `keeper` keeps.
    pub fn keynotes_kept_by(&self, keeper: &Keeper) -> usize {
        let of = |e: &Element| matches!(e, Element::Tag(t) if self.tags_keynote(t) && self.keynote_keeper(t).as_ref() == Some(keeper));
        self.elements.values().filter(|e| of(e)).count()
    }

    /// Tag `t` as a note on the place its leader ends at, saying `row` of the list there alone, its words where they were.
    pub(crate) fn keynote_here(&self, t: &Tag, row: &Item) -> Option<Tag> {
        let (anchor, head) = self.tag_head(t)?;
        let view = t.view.or_else(|| self.elements.get(t.host).and_then(|e| self.level_of(e)))?;
        let at = crate::geom::micron(self.tag_end(t, anchor));
        let from = |p: P2| crate::geom::micron(p - at);
        Some(Tag {
            host: view,
            view: Some(view),
            part: None,
            note: Some(Note { key: row.code.clone(), title: row.title.clone(), at }),
            offset: t.offset.map(|_| from(head)),
            leader_bend: t.leader_bend.map(|b| from(anchor + b)),
            leader_end: None,
            by_view: false,
            ..t.clone()
        })
    }

    /// Give `row` of the list to what keeps tag `t`'s number, for every tag of it. What it is, or why there is none. The project is
    /// [`ready`] for it.
    pub(crate) fn give_keynote(&mut self, t: &Tag, row: &Item) -> Result<Keeper, String> {
        let keeper = self.keynote_keeper(t).ok_or(NO_KEEPER)?;
        let (number, title) = names(self).map(|(n, t)| (n.to_string(), t.map(String::from))).ok_or("the project holds no keynotes yet")?;
        let values = [(Some(number), &row.code), (title, &row.title)];
        for (name, said) in values.into_iter().filter_map(|(n, v)| Some((n?, v))) {
            let v = Value::String(said.clone());
            match &keeper {
                Keeper::Element(id) => {
                    let params = self.elements.get_mut(*id).and_then(Element::params_mut).ok_or("it holds no parameters")?;
                    params.insert(name, v);
                }
                Keeper::Type(guid, ..) => {
                    let p = self.parameters.get_mut(&name).ok_or("the project has no such parameter")?;
                    p.type_values.insert(*guid, v);
                }
                Keeper::Material(material) => crate::materials::give(self, material, &name, v)?,
                // Its own is changed on the tag.
                Keeper::Place => {}
            }
        }
        Ok(keeper)
    }

    /// Field `name` of keynote tag `t`; none where it has no number.
    pub(crate) fn keynote_field(&self, t: &Tag, name: &str) -> Option<String> {
        let told = self.tagged_keynote(t)?;
        let said = if name == TITLE { told.title? } else { told.number };
        Some(said.to_string()).filter(|v| !v.trim().is_empty())
    }
}
