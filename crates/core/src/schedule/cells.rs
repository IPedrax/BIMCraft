//! A schedule's cells written ([`schedule_edit`]): what a cell's value is of its element or its type, whether it can be typed,
//! why not, and what may be chosen there. A cell is written by the command that sets the same thing anywhere else (`modify`,
//! `type`, `type_parameter`, `family`, `rename`), so what those hold a value to holds here; then the cell is read again, and one
//! that doesn't say what was typed is refused and taken back.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use bimcraft_i18n::ui_msg;
use serde_json::{Map, Value, json};

use super::{From, Kind, MULTI, field_value_with, own};
use crate::commands::{bad, category, element_id, ids_param, only};
use crate::engine::{Session, find};
use crate::family;
use crate::model::{Element, Id, Model, Schedule, Scope};
use crate::rooms::Rooms;

type R = Result<Value, String>;

/// The most cells one command writes.
pub const MAX_CELLS: usize = 20_000;
/// The most cells tried one by one where writing them all left the project wrong.
const ONE_BY_ONE: usize = 400;
/// The most values offered of a field's own.
const MAX_CHOICES: usize = 200;

/// Where a cell's value is kept, and so what writes it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Kept {
    /// A field of its element.
    Own(&'static str),
    /// Its element's name, which more than it may follow.
    Name,
    /// A value among its element's parameters.
    Params,
    /// A field of its type: the type's category, its name, and the field.
    Type(String, String, &'static str),
    /// Its type's value of a type parameter of the project.
    TypeParameter(String, String),
    /// Its family's type's value of a family parameter.
    FamilyType(String, String),
}

pub(crate) const WORKED_OUT: &str = ui_msg!("Worked out from the model: it changes with what it is worked out from");
const FORMULA: &str = ui_msg!("Worked out by a formula");
const LINKED: &str = ui_msg!("It is of a linked model: change it in that project");
const ON_TYPE: &str = ui_msg!("Set by the layers or the section of its type: edit the type");
pub(crate) const DICTIONARY: &str = ui_msg!("A read-only parameter: only its source sets it");
pub(crate) const NONE_HERE: &str = ui_msg!("This element has no such field");
const LOOKED_UP: &str = ui_msg!("Read from a key table: change it there, or pick another row");
const BY_LEVEL: &str = ui_msg!("Its height is up to a level: change its top constraint");

/// Where field `name` of element `e` is kept, or why it can't be written.
fn kept(m: &Model, e: &Element, name: &str) -> Result<Kept, &'static str> {
    let cat = m.filed_category(e);
    if cat == "sheet" && super::register::revision_of(name).is_some() {
        return Err(WORKED_OUT);
    }
    // A view of the View List: its name is typed, what it is and where it stands is read.
    if own(cat).1.iter().all(|(n, _, _)| *n != name)
        && own("view").1.iter().any(|(n, _, _)| *n == name)
        && m.views().iter().any(|id| m.elements.get(*id).is_some_and(|x| std::ptr::eq(x, e)))
    {
        return if name == "View Name" { Ok(Kept::Name) } else { Err(WORKED_OUT) };
    }
    let from = |cat: &str| own(cat).1.iter().find(|(n, _, _)| *n == name).map(|(_, _, from)| from);
    if super::wall_structural(m, cat, name) {
        return Ok(Kept::Own("structural"));
    }
    if let Some(from) = from(cat) {
        return own_field(m, e, from);
    }
    if let Some(p) = m.family_of(e).and_then(|f| f.parameters.iter().find(|p| p.name == name)) {
        return family_parameter(m, e, p);
    }
    let Some(p) = m.parameters.get(held(m, e, name)).filter(|p| p.categories.iter().any(|c| c == cat)) else {
        if crate::key_tables::look(m, cat, name).is_some() {
            return Err(LOOKED_UP);
        }
        if super::over_level(m, cat, name)
            || super::head_height(m, cat, name)
            || super::finish(m, cat, name).is_some()
            || (name == "Level" && super::LEVEL_WORKED_OUT.contains(&cat))
        {
            return Err(WORKED_OUT);
        }
        // The first Mark, Comments or Type Mark typed in the project makes the parameter, as `modify` and `type_parameter` do.
        if let Some(given) = crate::type_mark::unset_of(m, cat).find(|g| g.name == name) {
            return of_parameter(e, given.scope);
        }
        // What only a schedule of several categories has.
        return from(MULTI).map_or(Err(NONE_HERE), |from| own_field(m, e, from));
    };
    if p.read_only {
        return Err(DICTIONARY);
    }
    of_parameter(e, p.scope)
}

/// Where a project parameter's value for `e` is kept: its own, or its type's.
fn of_parameter(e: &Element, scope: Scope) -> Result<Kept, &'static str> {
    match scope {
        Scope::Instance => Ok(Kept::Params),
        Scope::Type => match (e.family(), crate::parameters::type_entry(e)) {
            (Some((f, t)), _) => Ok(Kept::TypeParameter(f.to_string(), t.to_string())),
            (None, Some((_, t))) => Ok(Kept::TypeParameter(String::new(), t)),
            _ => Err(NONE_HERE),
        },
    }
}

/// Where a field its category, or every one, has of its own is kept.
fn own_field(m: &Model, e: &Element, from: &From) -> Result<Kept, &'static str> {
    match from {
        From::Param => Ok(Kept::Params),
        From::Level if !matches!(e, Element::Nested(_)) => Ok(Kept::Own("level")),
        From::Flag("structural") => Ok(Kept::Own("structural")),
        From::Key(k) => key(m, e, k),
        _ => Err(WORKED_OUT),
    }
}

/// The parameter field `name` of `e` is of: a schedule of several categories calls the marks and comments by their first names,
/// whatever the project calls them now.
fn held<'a>(m: &'a Model, e: &Element, name: &'a str) -> &'a str {
    if m.parameters.get(name).is_some_and(|p| p.categories.iter().any(|c| c == m.filed_category(e))) {
        return name;
    }
    crate::type_mark::named(m, name).unwrap_or(name)
}

fn family_parameter(m: &Model, e: &Element, p: &family::Parameter) -> Result<Kept, &'static str> {
    if p.driven().is_some() {
        return Err(FORMULA);
    }
    if p.reporting || matches!(p.kind, family::Kind::FamilyType) {
        return Err(WORKED_OUT);
    }
    if p.instance {
        return Ok(Kept::Params);
    }
    match e.family() {
        Some((f, t)) if m.families.contains_key(f) => Ok(Kept::FamilyType(f.to_string(), t.to_string())),
        _ => Err(NONE_HERE),
    }
}

/// Where what an element's JSON says under `key` is kept.
fn key(m: &Model, e: &Element, key: &str) -> Result<Kept, &'static str> {
    let cat = m.filed_category(e);
    let of_type = |k: &'static str| match (e.family(), crate::parameters::type_entry(e)) {
        // A family's sizes are its parameters of the name.
        (Some(_), _) => {
            let name = if k == "width" { "Width" } else { "Height" };
            let p = m.family_of(e).and_then(|f| f.parameters.iter().find(|p| p.name == name)).ok_or(WORKED_OUT)?;
            family_parameter(m, e, p)
        }
        (None, Some((_, t))) => Ok(Kept::Type(cat.to_string(), t, k)),
        _ => Err(WORKED_OUT),
    };
    match (key, e) {
        ("mark", Element::Door(_) | Element::Window(_)) => Ok(Kept::Own("mark")),
        ("name", Element::Level(_) | Element::Sheet(_)) => Ok(Kept::Name),
        ("name", Element::Room(_) | Element::UnplacedRoom(_) | Element::Grid(_) | Element::Mass(_) | Element::Toposolid(_)) => {
            Ok(Kept::Own("name"))
        }
        ("number", Element::Room(_) | Element::UnplacedRoom(_) | Element::Sheet(_)) => Ok(Kept::Own("number")),
        // Its column reads it as its set first spelled it.
        ("spelled", Element::Area(_)) => Ok(Kept::Own("name")),
        ("type", Element::Area(_)) => Ok(Kept::Own("type")),
        ("comments", Element::Area(_)) => Ok(Kept::Own("comments")),
        ("mark" | "comments", Element::RevisionCloud(c)) if m.revision(c.revision).is_some_and(|(_, r)| r.issued) => {
            Err(ui_msg!("Its revision is issued"))
        }
        ("mark", Element::RevisionCloud(_)) => Ok(Kept::Own("mark")),
        ("comments", Element::RevisionCloud(_)) => Ok(Kept::Own("comments")),
        ("mark", Element::DetailLine(l)) if l.cloud.is_some() => Ok(Kept::Own("mark")),
        ("comments", Element::DetailLine(l)) if l.cloud.is_some() => Ok(Kept::Own("comments")),
        ("created_by", Element::Sheet(_)) => Ok(Kept::Own("created_by")),
        ("approved_by", Element::Sheet(_)) => Ok(Kept::Own("approved_by")),
        ("date", Element::Sheet(_)) => Ok(Kept::Own("date")),
        ("scale_override", Element::Sheet(_)) => Ok(Kept::Own("scale_override")),
        // Its last revision's number, or the text typed for a sheet that has none.
        ("revision", Element::Sheet(sh))
            if m.sheets()
                .into_iter()
                .filter(|id| m.sheet(*id).is_some_and(|s| s.number == sh.number))
                .all(|id| m.current_revision(id).is_none()) =>
        {
            Ok(Kept::Own("revision"))
        }
        ("sill", Element::Window(o)) if o.cell.is_none() => Ok(Kept::Own("sill")),
        ("text", Element::Text(_)) => Ok(Kept::Own("text")),
        ("offset", Element::Floor(_) | Element::Ceiling(_) | Element::Roof(_)) => Ok(Kept::Own("offset")),
        ("offset", Element::Component(c)) if c.host.is_none() => Ok(Kept::Own("offset")),
        ("offset_from_host", Element::Component(_)) => Ok(Kept::Own("offset_from_host")),
        ("system", _) if crate::model::RUN_CATEGORIES.contains(&cat) => Ok(Kept::Own("system")),
        ("grade" | "layer" | "diameter", Element::Rebar(_)) => Ok(Kept::Own(if key == "grade" {
            "grade"
        } else if key == "layer" {
            "layer"
        } else {
            "diameter"
        })),
        ("type", _) if crate::parameters::type_entry(e).is_some() => Ok(Kept::Own("type")),
        ("height", Element::Wall(w)) => {
            if w.top_level.is_some() || w.attach_top.is_some() || w.attach_base.is_some() {
                Err(BY_LEVEL)
            } else {
                Ok(Kept::Own("height"))
            }
        }
        ("height", Element::Column(c) | Element::StructuralColumn(c)) => {
            if c.top_level.is_some() || c.attach_top.is_some() || c.attach_base.is_some() { Err(BY_LEVEL) } else { Ok(Kept::Own("height")) }
        }
        // A column family's between two levels is as tall as they are apart.
        ("height", Element::Component(c)) if c.top_level.is_some() => Err(BY_LEVEL),
        ("width", Element::Door(o) | Element::Window(o)) if o.cell.is_none() => of_type("width"),
        ("height", Element::Door(o) | Element::Window(o)) if o.cell.is_none() => of_type("height"),
        ("width", Element::Column(_) | Element::Footing(_)) => of_type("width"),
        ("depth", Element::Column(_) | Element::Footing(_)) => of_type("depth"),
        ("height", Element::Footing(_)) => of_type("height"),
        ("width", _) if matches!(cat, "pipe" | "conduit" | "cable" | "wire" | "downconductor" | "groundconductor") => of_type("width"),
        ("width" | "depth" | "thickness" | "height", _) if crate::parameters::type_entry(e).is_some() => Err(ON_TYPE),
        _ => Err(WORKED_OUT),
    }
}

/// Whether field `name` of element `id` can be typed in schedule `sc`, and when it can't, why.
pub fn editable(m: &Model, sc: &Schedule, id: Id, name: &str) -> Result<(), &'static str> {
    if sc.fields.iter().any(|f| f.name == name && f.formula.is_some()) {
        return Err(FORMULA);
    }
    if sc.takeoff.is_some() {
        return Err(WORKED_OUT);
    }
    if crate::link::is_linked(id) {
        return Err(LINKED);
    }
    let e = m.elements.get(id).ok_or(NONE_HERE)?;
    // A curtain wall's parts, a wall's sweeps, a mass's floors and a roof's boards are rows of their host's.
    let listed = category(&sc.of);
    if listed != MULTI && listed != "view" && !m.filed_under(e, &listed) {
        return Err(WORKED_OUT);
    }
    // In a schedule of several categories a size is what each has of its own; a family's parameter that happens to be called so
    // isn't shown there.
    if listed == MULTI
        && !own(m.filed_category(e)).1.iter().any(|(n, _, _)| *n == name)
        && own(MULTI).1.iter().any(|(n, _, from)| *n == name && matches!(from, From::Shared))
        && crate::type_mark::named(m, name).is_none()
    {
        return Err(WORKED_OUT);
    }
    kept(m, e, name).map(|_| ())
}

/// Whether field `name` of element `id` can be written, in a schedule or not ([`set`]), and when it can't, why.
pub(crate) fn writable(m: &Model, id: Id, name: &str) -> Result<(), &'static str> {
    kept(m, m.elements.get(id).ok_or(NONE_HERE)?, name).map(|_| ())
}

/// The type a cell's value is of, and how many elements are of it: what else changes with the cell. None for a value of the
/// element's own.
pub fn shared_with(m: &Model, id: Id, name: &str) -> Option<(String, usize)> {
    let e = m.elements.get(id)?;
    if !matches!(kept(m, e, name).ok()?, Kept::Type(..) | Kept::TypeParameter(..) | Kept::FamilyType(..)) {
        return None;
    }
    let (_, label) = crate::parameters::type_entry(e)?;
    let of = m.elements.values().filter(|x| x.category() == e.category());
    let count = of.filter(|x| crate::parameters::type_entry(x).is_some_and(|(_, l)| l == label)).count();
    Some((label, count))
}

/// What may be chosen in a cell: its category's types, the levels, the phases, the materials, or the values its field has in
/// other elements of the category.
pub fn choices(m: &Model, id: Id, name: &str) -> Vec<String> {
    let Some(e) = m.elements.get(id) else { return Vec::new() };
    let Ok(at) = kept(m, e, name) else { return Vec::new() };
    let param = m.parameters.get(held(m, e, name));
    // A pick is a row of its table, in the table's order.
    if let Some(table) = param.filter(|p| p.kind == crate::model::ParameterKind::Key).and_then(|p| m.key_tables.get(p.table.as_ref()?)) {
        return table.in_order().into_iter().map(|(key, _)| key.clone()).collect();
    }
    if let Some(p) = param.filter(|p| p.kind == crate::model::ParameterKind::Image) {
        return crate::photos::names(m, held(m, e, name), p);
    }
    let owned = |v: Vec<&str>| v.into_iter().map(String::from).collect::<Vec<_>>();
    match (&at, name) {
        (Kept::Own("type"), _) => match (e.family(), e) {
            (Some((f, _)), _) => m.families.get(f).map(|f| f.types.keys().cloned().collect()).unwrap_or_default(),
            // Those of its set: another's would leave it in no loop.
            (None, Element::Area(a)) => {
                m.area_types.iter().filter(|(_, t)| Some(t.set.as_str()) == a.set(m)).map(|(n, _)| n.clone()).collect()
            }
            (None, _) => owned(m.type_names(e.category())),
        },
        (Kept::Own("level"), _) => {
            let mut levels: Vec<_> = m.elements.values().filter_map(|e| if let Element::Level(l) = e { Some(l) } else { None }).collect();
            levels.sort_by(|a, b| a.elevation.total_cmp(&b.elevation));
            levels.into_iter().map(|l| l.name.clone()).collect()
        }
        (Kept::Params, crate::phasing::CREATED | crate::phasing::DEMOLISHED) => m.phases.clone(),
        _ if m.family_of(e).is_some_and(|f| f.parameters.iter().any(|p| p.name == name && p.kind == family::Kind::Material)) => {
            m.materials.keys().cloned().collect()
        }
        // What was typed there before.
        (Kept::Params | Kept::Own(_) | Kept::TypeParameter(..), _) => {
            let mut said = BTreeSet::new();
            for x in m.elements.values().filter(|x| m.filed_category(x) == m.filed_category(e)) {
                let own = match x {
                    Element::Room(r) if name == "Name" => Some(r.name.as_str()),
                    Element::UnplacedRoom(r) if name == "Name" => Some(r.name.as_str()),
                    Element::Area(a) if name == "Name" => Some(a.name.as_str()),
                    Element::Area(a) => Some(a.comments.as_str()),
                    _ => match param {
                        Some(p) => crate::parameters::value_of(m, x, held(m, x, name), p).and_then(Value::as_str),
                        None => x.params().and_then(|p| p.get(name)).and_then(Value::as_str),
                    },
                };
                if let Some(v) = own.filter(|v| !v.is_empty()) {
                    said.insert(v.to_string());
                }
                if said.len() >= MAX_CHOICES {
                    break;
                }
            }
            said.into_iter().collect()
        }
        _ => Vec::new(),
    }
}

/// Whether a cell holds one of its [`choices`] and nothing else: a type, a level, a phase, a material or a row of a key table.
pub fn one_of_its_choices(m: &Model, id: Id, name: &str) -> bool {
    let Some(e) = m.elements.get(id) else { return false };
    match kept(m, e, name) {
        Ok(Kept::Own("type" | "level")) => true,
        Ok(Kept::Params) if matches!(name, crate::phasing::CREATED | crate::phasing::DEMOLISHED) => true,
        Ok(Kept::Params | Kept::TypeParameter(..))
            if m.parameters.get(held(m, e, name)).is_some_and(|p| p.kind == crate::model::ParameterKind::Key) =>
        {
            true
        }
        Ok(_) => m.family_of(e).is_some_and(|f| f.parameters.iter().any(|p| p.name == name && p.kind == family::Kind::Material)),
        Err(_) => false,
    }
}

/// `text` without the commas that group its thousands, as a field that shows them writes a number (`1,200 m³/h`); none when its
/// commas group nothing, as a decimal comma's (`600,5`).
fn ungrouped(text: &str) -> Option<String> {
    let text = text.trim();
    let digits = text.strip_prefix('-').unwrap_or(text);
    let end = digits.find(|c: char| !c.is_ascii_digit() && c != ',').unwrap_or(digits.len());
    let mut parts = digits.get(..end)?.split(',');
    let first = parts.next()?;
    let rest: Vec<&str> = parts.collect();
    let groups = (1..=3).contains(&first.len()) && !first.starts_with('0') && !rest.is_empty() && rest.iter().all(|p| p.len() == 3);
    groups.then(|| text.replace(',', ""))
}

/// What is typed in a cell holding `kind`, as the model keeps it: a length in mm, an area in m², a yes or no. A text typed as a
/// length is read in the project's units; null and an empty text are no value.
pub fn typed(m: &Model, kind: Kind, v: &Value) -> Result<Value, String> {
    typed_as(m, kind, None, v)
}

/// [`typed`], in a column of `format`, whose own unit it is in where it has one.
fn typed_as(m: &Model, kind: Kind, format: Option<&super::FieldFormat>, v: &Value) -> Result<Value, String> {
    let (units, display) = super::in_unit(m.units, &m.display, kind, format);
    let text = match v {
        Value::Null => return Ok(Value::Null),
        _ if kind == Kind::Image && crate::photos::id_of(v).is_some() => return Ok(v.clone()),
        Value::String(s) if s.trim().is_empty() => return Ok(Value::Null),
        Value::String(s) => s.trim(),
        Value::Bool(_) if kind == Kind::YesNo => return Ok(v.clone()),
        Value::Number(n) if !matches!(kind, Kind::Text | Kind::YesNo | Kind::Image) => {
            return n.as_f64().filter(|x| x.is_finite()).map(|x| json!(x)).ok_or_else(|| format!("{v} is no number"));
        }
        Value::Number(n) if kind == Kind::Text => return Ok(json!(n.to_string())),
        _ => return Err(format!("{v} is no value of a cell")),
    };
    // A decimal comma, as many languages write it, where no point says which is which.
    let pointed = |s: &str| {
        let s = s.trim().replace(['\u{a0}', ' '], "");
        if s.contains('.') { s.replace(',', "") } else { s.replace(',', ".") }
    };
    let number = |s: &str| pointed(s).parse::<f64>().ok().filter(|x| x.is_finite());
    // Of a value in the project's units, without the unit it may be shown with.
    let bare = |s: &str| s.trim_end_matches(|c: char| !c.is_ascii_digit() && c != '.').to_string();
    match kind {
        Kind::Text => Ok(json!(text)),
        // `write_cells` makes a picture of what is given for one before it gets here.
        Kind::Image => Err(format!("`{text}` is no picture")),
        Kind::Length => {
            let text = if units.decimals().is_some() && !text.contains('.') { text.replace(',', ".") } else { text.to_string() };
            units.parse(&text).map(|x| json!(x)).ok_or_else(|| format!("`{text}` is no length"))
        }
        Kind::Number => number(text).map(|x| json!(x)).ok_or_else(|| format!("`{text}` is no number")),
        // One of the unit shown, in m² or m³.
        Kind::Area | Kind::Volume => {
            let one = if kind == Kind::Area { display.area(units, 1e6).0 } else { display.volume(units, 1e9).0 };
            number(&bare(text)).filter(|_| one > 0.0).map(|x| json!(x / one)).ok_or_else(|| format!("`{text}` is no number"))
        }
        Kind::Power => m.units.parse_power(&pointed(text)).map(|x| json!(x)).ok_or_else(|| format!("`{text}` is no power")),
        Kind::Airflow => m.units.parse_airflow(&pointed(text)).map(|x| json!(x)).ok_or_else(|| format!("`{text}` is no airflow")),
        Kind::YesNo => {
            let is = |word: &str| text.eq_ignore_ascii_case(word) || text.to_lowercase() == m.language.word(word).to_lowercase();
            if is("Yes") || is("true") || text == "1" {
                Ok(json!(true))
            } else if is("No") || is("false") || text == "0" {
                Ok(json!(false))
            } else {
                Err(format!("`{text}` is neither yes nor no"))
            }
        }
    }
}

/// The `more` texts that go on from `from`: numbers by the step between the last two (by one after a single text that ends in
/// digits, `D-01`, `D-02`), else `from` again and again.
pub fn series(from: &[String], more: usize) -> Vec<String> {
    let split = |s: &str| -> Option<(String, i64, usize)> {
        let digits = s.chars().rev().take_while(char::is_ascii_digit).count();
        let (head, tail) = s.split_at(s.len().checked_sub(digits)?);
        // A decimal's or a negative number's digits are no counter.
        let counts = digits > 0 && digits < 16 && !head.ends_with(['.', ',']) && head != "-";
        counts.then(|| Some((head.to_string(), tail.parse().ok()?, digits))).flatten()
    };
    let Some(last) = from.last() else { return Vec::new() };
    let parts: Option<Vec<_>> = from.iter().map(|s| split(s)).collect();
    if let Some((head, at, digits)) = split(last)
        && let Some(parts) = parts
        && parts.iter().all(|(h, _, _)| *h == head)
    {
        let steps: Vec<i64> = parts.windows(2).map(|w| w[1].1.saturating_sub(w[0].1)).collect();
        // One number alone is copied; one with a name counts on.
        let step = match steps.first() {
            Some(s) if steps.iter().all(|x| x == s) => Some(*s),
            None if !head.is_empty() => Some(1),
            _ => None,
        };
        if let Some(step) = step {
            let on = |n: usize| at.saturating_add(step.saturating_mul(i64::try_from(n).unwrap_or(i64::MAX)));
            if on(more) >= 0 {
                return (1..=more).map(|n| format!("{head}{:0digits$}", on(n))).collect();
            }
        }
    }
    from.iter().cycle().take(more).cloned().collect()
}

/// Runs command `id` within this one.
pub(crate) fn run(s: &mut Session, id: &str, p: &Value) -> R {
    let c = find(id).ok_or_else(|| format!("no command `{id}`"))?;
    (c.run)(s, p)
}

/// Writes `value`, as the model keeps it, in field `name` of element `id`, where `at` says it is kept.
fn write(s: &mut Session, id: Id, name: &str, at: &Kept, value: &Value) -> Result<(), String> {
    let before = Arc::clone(&s.model);
    let name = before.elements.get(id).map_or(name, |e| held(&before, e, name));
    let map = |k: &str, v: Value| Value::Object(Map::from_iter([(k.to_string(), v)]));
    let family_kind = |m: &Model| Some(m.family_of(m.elements.get(id)?)?.parameters.iter().find(|p| p.name == name)?.kind);
    // A family's areas and volumes are in mm² and mm³.
    let stored = match (family_kind(&s.model), value.as_f64()) {
        (Some(family::Kind::Area), Some(x)) => json!(x * 1e6),
        (Some(family::Kind::Volume), Some(x)) => json!(x * 1e9),
        _ => value.clone(),
    };
    let done = match at {
        Kept::Own(k) => {
            // An own text let go of is empty; a number has to be one.
            let v = match (value, *k) {
                (Value::Null, "mark" | "name" | "number" | "text" | "system" | "grade" | "layer" | "comments") => json!(""),
                (Value::Null, _) => return Err("it needs a value".into()),
                (v, _) => v.clone(),
            };
            let mut p = map(k, v);
            p["id"] = json!(id);
            run(s, "modify", &p)
        }
        Kept::Name => run(s, "rename", &json!({"id": id, "rename": value.as_str().unwrap_or_default()})),
        // Nothing is let go of where the project has no parameter for it yet.
        Kept::Params | Kept::TypeParameter(..)
            if value.is_null()
                && before.elements.get(id).is_some_and(|e| crate::type_mark::unset(&before, before.filed_category(e), name)) =>
        {
            return Ok(());
        }
        Kept::Params => run(s, "modify", &json!({"id": id, "params": map(name, stored)})),
        Kept::Type(cat, t, k) => {
            if value.is_null() {
                return Err("it needs a value".into());
            }
            let mut p = map(k, value.clone());
            (p["category"], p["name"]) = (json!(cat), json!(t));
            run(s, "type", &p)
        }
        Kept::TypeParameter(f, t) if f.is_empty() => {
            let cat = s.model.elements.get(id).map(|e| e.category().to_string());
            run(s, "type_parameter", &json!({"category": cat, "type": t, "values": map(name, stored)}))
        }
        Kept::TypeParameter(f, t) => run(s, "type_parameter", &json!({"family": f, "type": t, "values": map(name, stored)})),
        Kept::FamilyType(f, t) => run(s, "family", &json!({"name": f, "types": map(t, map(name, stored))})),
    };
    done.map(|_| ())
}

/// Whether `value` is a row of its table, where `name`, kept `at`, is a pick from one; if not, why.
fn in_its_table(m: &Model, name: &str, at: &Kept, value: &Value) -> Result<(), String> {
    match m.parameters.get(name).filter(|_| matches!(at, Kept::Params | Kept::TypeParameter(..)) && !value.is_null()) {
        Some(p) if !crate::key_tables::picks(m, p, value) => Err(crate::key_tables::no_row(m, name, p, value)),
        _ => Ok(()),
    }
}

/// Writes `value`, as the model keeps it ([`typed`]), in field `name` of element `id` as its cell in a schedule is written, for
/// what shows the field elsewhere: a title block's label on its sheet.
pub(crate) fn set(s: &mut Session, id: Id, name: &str, value: &Value) -> Result<(), String> {
    let m = Arc::clone(&s.model);
    let e = m.elements.get(id).ok_or(NONE_HERE)?;
    let at = kept(&m, e, name)?;
    in_its_table(&m, held(&m, e, name), &at, value)?;
    write(s, id, name, &at, value)
}

/// Whether a cell says `value` now that it is written.
fn says(kind: Kind, value: &Value, now: Option<&Value>) -> bool {
    match (value, now) {
        (Value::Null, None) => true,
        // What is let go of may have something under it: a family's own value, the first phase, a zero.
        (Value::Null, Some(_)) => true,
        (v, Some(now)) => match (v.as_f64(), now.as_f64()) {
            (Some(a), Some(b)) => (a - b).abs() <= 1e-3f64.max(a.abs() * 1e-6),
            _ => v == now || (kind == Kind::YesNo && v.as_bool() == now.as_bool()),
        },
        (Value::Bool(false), None) => true,
        (_, None) => false,
    }
}

/// One cell to write.
struct Cell {
    id: Id,
    field: String,
    kind: Kind,
    at: Kept,
    value: Value,
    /// Which of `set` asked for it.
    of: usize,
}

/// Writes `cell`, or leaves the project as it was and says why.
fn put(s: &mut Session, cell: &Cell, checked: bool) -> Result<(), String> {
    let before = Arc::clone(&s.model);
    let result = write(s, cell.id, &cell.field, &cell.at, &cell.value).and_then(|()| {
        // Only what may be worked out some other way is read again: an own text is what was written.
        if !matches!((&cell.at, &cell.value), (Kept::Own(_) | Kept::Name | Kept::Params, Value::String(_) | Value::Null)) {
            if cell.kind == Kind::Image {
                let now = crate::photos::of_row(&s.model, &[cell.id], &cell.field).map(|(id, _)| id);
                if now != crate::photos::id_of(&cell.value) {
                    return Err("something else sets it, and it would not stay as given".into());
                }
                return if checked { s.model.check() } else { Ok(()) };
            }
            let now = field_value_with(&s.model, cell.id, &cell.field, &Rooms::new(&s.model)).map(|(_, v)| v);
            if !says(cell.kind, &cell.value, now.as_ref()) {
                return Err("something else sets it, and it would not stay as typed".into());
            }
        }
        if checked { s.model.check() } else { Ok(()) }
    });
    if result.is_err() {
        s.model = before;
    }
    result
}

/// `schedule_edit`: writes a schedule's cells.
pub(crate) fn schedule_edit(s: &mut Session, p: &Value) -> R {
    let c = "schedule_edit";
    only(c, p, &["schedule", "set", "dry_run"])?;
    let dry_run = match p.get("dry_run") {
        None | Some(Value::Null) => false,
        Some(v) => v.as_bool().ok_or_else(|| bad(c, "`dry_run` is true or false"))?,
    };
    let sc = match p.get("schedule") {
        None | Some(Value::Null) => return Err(bad(c, "`schedule` is required: a schedule's name or id, or a category")),
        Some(v) => find_schedule(&s.model, v).ok_or_else(|| bad(c, format!("there's no schedule {v}")))?.1,
    };
    let set = p.get("set").and_then(Value::as_array).ok_or_else(|| bad(c, "`set` is a list of {ids, field, value}"))?;
    if set.is_empty() {
        return Err(bad(c, "`set` has no cells"));
    }
    let started = Arc::clone(&s.model);
    let Written { changed, types, refused } = write_cells(s, c, &sc, set)?;
    if changed.is_empty() {
        s.model = started;
        let first = refused.first().and_then(|r| r.get("reason")).and_then(Value::as_str).unwrap_or("nothing to write");
        return Err(bad(c, format!("no cell was changed: {first}")));
    }
    if dry_run {
        s.model = started;
    }
    Ok(json!({"schedule": sc.name, "changed": changed, "types": types, "refused": refused, "dry_run": dry_run}))
}

/// What [`write_cells`] did: the cells written as they are now, the types changed with how many elements each has, and the
/// cells it left with why, each by its place in `set`.
pub(super) struct Written {
    pub changed: Vec<Value>,
    pub types: Vec<Value>,
    pub refused: Vec<Value>,
}

/// Writes `set`, a list of `{ids, field, value}`, in the cells of schedule `sc`, for command `c`.
pub(super) fn write_cells(s: &mut Session, c: &str, sc: &Schedule, set: &[Value]) -> Result<Written, String> {
    let mut refused: Vec<Value> = Vec::new();
    // The pictures given, taken into the project first; what is none is refused at its cell.
    let is_picture = |m: &Model, entry: &Value| {
        let field = entry.get("field").and_then(Value::as_str);
        field.and_then(|f| m.parameters.get(f)).is_some_and(|p| p.kind == crate::model::ParameterKind::Image)
    };
    let mut pictures: BTreeMap<usize, Result<Value, String>> = BTreeMap::new();
    let mut last: Option<(&Value, Result<Value, String>)> = None;
    for (i, entry) in set.iter().enumerate().take(MAX_CELLS) {
        if let Some(v) = entry.get("value").filter(|_| is_picture(&s.model, entry)) {
            // One photo pasted down a column is read once.
            let taken = match last.take().filter(|(was, _)| *was == v) {
                Some((_, taken)) => taken,
                None => crate::photos::taken(s.model_mut(), v),
            };
            pictures.insert(i, taken.clone());
            last = Some((v, taken));
        }
    }
    // Each picture an entry of the library's before the first cell that holds it is checked.
    if !pictures.is_empty() {
        s.model_mut().sync_library();
    }
    let started = Arc::clone(&s.model);
    let m = &*started;
    let mut cells: Vec<Cell> = Vec::new();
    // What is to be written where a type keeps it, so two cells of one type don't undo each other.
    let mut types: BTreeMap<(Kept, String), (Value, usize)> = BTreeMap::new();
    // The cells that say what one before them says of the same type: written with it, or refused with it.
    let mut with: Vec<(usize, Value)> = Vec::new();
    let mut kinds: BTreeMap<(String, String), Option<Kind>> = BTreeMap::new();
    for (of, entry) in set.iter().enumerate() {
        only(c, entry, &["id", "ids", "field", "value"])?;
        let field = entry.get("field").and_then(Value::as_str).ok_or_else(|| bad(c, "each of `set` needs a `field`, by its name"))?;
        let value = entry.get("value").ok_or_else(|| bad(c, "each of `set` needs a `value`; null lets go of the one it has"))?;
        let ids = ids_param(c, m, entry)?;
        if cells.len() + ids.len() > MAX_CELLS {
            return Err(bad(c, format!("more than {MAX_CELLS} cells in one command")));
        }
        for id in ids {
            let Some(e) = m.elements.get(id) else { continue };
            let known = kinds.entry((m.filed_category(e).to_string(), field.to_string())).or_insert_with(|| {
                super::fields(m, m.filed_category(e))
                    .into_iter()
                    .chain(super::fields(m, MULTI))
                    .chain(super::fields(m, "view"))
                    .find(|(n, _)| n == field)
                    .map(|(_, k)| k)
            });
            let ready = || -> Result<Option<Cell>, String> {
                editable(m, sc, id, field).map_err(String::from)?;
                let at = kept(m, e, field)?;
                let kind = known.ok_or_else(|| String::from(NONE_HERE))?;
                let value = match pictures.get(&of) {
                    Some(given) if kind == Kind::Image => given.as_ref().map_err(String::clone)?,
                    _ => value,
                };
                let format = sc.fields.iter().find(|f| f.name == field).and_then(|f| f.format.as_ref());
                let grouped = format.is_some_and(|f| f.thousands == Some(true));
                let plain = value.as_str().filter(|_| grouped && kind.numeric()).and_then(ungrouped).map(Value::String);
                let mut value = typed_as(m, kind, format, plain.as_ref().unwrap_or(value))?;
                // A phase is one of the project's, a level one of its levels: said here, for the reason to be plain.
                if at == Kept::Own("type") && value.is_null() {
                    return Err("it needs a type".into());
                }
                in_its_table(m, held(m, e, field), &at, &value)?;
                if at == Kept::Own("number") && value.is_number() {
                    value = json!(value.to_string());
                }
                Ok(Some(Cell { id, field: field.to_string(), kind, at, value, of }))
            };
            match ready() {
                Ok(Some(cell)) => {
                    if matches!(cell.at, Kept::Type(..) | Kept::TypeParameter(..) | Kept::FamilyType(..)) {
                        match types.get(&(cell.at.clone(), cell.field.clone())) {
                            Some((v, first)) if *v == cell.value => {
                                with.push((*first, json!({"set": of, "id": id, "field": field})));
                                continue;
                            }
                            Some((v, _)) => {
                                let why = format!("another cell sets its type's value to {v}");
                                refused.push(json!({"set": of, "id": id, "field": field, "reason": why}));
                                continue;
                            }
                            None => {
                                types.insert((cell.at.clone(), cell.field.clone()), (cell.value.clone(), cells.len()));
                            }
                        }
                    }
                    cells.push(cell);
                }
                Ok(None) => {}
                Err(why) => refused.push(json!({"set": of, "id": id, "field": field, "reason": why})),
            }
        }
    }
    let no = |cell: &Cell, why: &str| json!({"set": cell.of, "id": cell.id, "field": cell.field, "reason": why});
    let write_all = |s: &mut Session, checked: bool| {
        let (mut done, mut not) = (Vec::new(), Vec::new());
        for (i, cell) in cells.iter().enumerate() {
            match put(s, cell, checked) {
                Ok(()) => done.push(i),
                Err(why) => {
                    not.push(no(cell, &why));
                    for (_, same) in with.iter().filter(|(first, _)| *first == i) {
                        let mut same = same.clone();
                        same["reason"] = json!(why);
                        not.push(same);
                    }
                }
            }
        }
        (done, not)
    };
    let (mut done, mut not) = write_all(s, false);
    // All together they may leave the project wrong: then each is tried on its own, and only the wrong ones are left out.
    if !done.is_empty()
        && let Err(why) = s.model.check()
    {
        s.model = Arc::clone(&started);
        if cells.len() > ONE_BY_ONE {
            return Err(bad(c, format!("nothing is changed: {why}")));
        }
        (done, not) = write_all(s, true);
    }
    refused.append(&mut not);
    // Which types changed, and how many elements are of each.
    let mut reached: BTreeMap<String, usize> = BTreeMap::new();
    for i in &done {
        if let Some(cell) = cells.get(*i)
            && let Some((t, n)) = shared_with(m, cell.id, &cell.field)
        {
            reached.insert(t, n);
        }
    }
    let changed: Vec<Value> = done
        .iter()
        .filter_map(|i| cells.get(*i))
        .map(|cell| {
            let now = field_value_with(&s.model, cell.id, &cell.field, &Rooms::new(&s.model)).map_or(Value::Null, |(_, v)| v);
            json!({"id": cell.id, "field": cell.field, "value": now})
        })
        .collect();
    let types = reached.into_iter().map(|(t, n)| json!({"type": t, "elements": n})).collect();
    Ok(Written { changed, types, refused })
}

/// The type that keeps what element `id` says in field `name`; none for a value of the element's own.
pub(super) fn type_of(m: &Model, id: Id, name: &str) -> Option<String> {
    let e = m.elements.get(id)?;
    if !matches!(kept(m, e, name).ok()?, Kept::Type(..) | Kept::TypeParameter(..) | Kept::FamilyType(..)) {
        return None;
    }
    crate::parameters::type_entry(e).map(|(_, label)| format!("{}: {label}", m.filed_category(e)))
}

/// The schedule command `c`'s parameter `schedule` names ([`find_schedule`]).
pub(super) fn named_in(c: &str, m: &Model, p: &Value) -> Result<(Option<Id>, Schedule), String> {
    match p.get("schedule") {
        None | Some(Value::Null) => Err(bad(c, "`schedule` is required: a schedule's name or id, or a category")),
        Some(v) => find_schedule(m, v).ok_or_else(|| bad(c, format!("there's no schedule {v}"))),
    }
}

/// The schedule `v` names, and its element where it is one: by its name, its id or its GUID, or a category's own.
pub(super) fn find_schedule(m: &Model, v: &Value) -> Option<(Option<Id>, Schedule)> {
    let at = v.as_str().and_then(|s| super::named(m, s)).or_else(|| element_id("", m, v).ok());
    if let Some((id, Element::Schedule(sc))) = at.and_then(|id| Some((id, m.elements.get(id)?))) {
        return Some((Some(id), sc.clone()));
    }
    let name = v.as_str()?;
    let cat = super::builtin(Some(name), None).map_or_else(|| category(name), |(cat, _)| cat.to_string());
    super::categories().contains(&cat.as_str()).then(|| super::standard(m, &cat))
}
