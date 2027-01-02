//! Parameter Properties, Revit's dialog over Family Types for New Parameter and Edit Parameter (egui's `types_dialog.rs`, `Editing`): family
//! parameter or shared parameter (picked from a shared parameters file, its name and kind the file's), its name, Type or Instance, reporting,
//! what it holds, and the heading it is listed under. It is a page of Family Types here, its boxes among Family Types' own (`NAME`, `OWN`,
//! `FILE`), and OK is one `family` command: the `parameter` patch, which renames wherever the parameter is named.

use std::path::Path;

use bimcraft_core::family::{Category, Currency, Family, Group, Kind, Parameter, Under, multiline};
use bimcraft_core::ids::Guid;
use bimcraft_core::shared_parameters::SharedFile;
use rune::TextEdit;
use serde_json::{Map, Value, json};

use crate::discipline::{Cell, Choice, Section};
use crate::family::category::{CATEGORIES, label};
use crate::family::props::associate::kind_name;
use crate::lang::{t, tf};

/// The places of the boxes Family Types shares with its Parameter Properties page: the name, the heading of its own, the shared file.
pub(super) const NAME: usize = 1;
pub(super) const OWN: usize = 2;
pub(super) const FILE: usize = 3;

/// The lists' places: what Family Types' choice numbers mean on this page.
pub(super) const KIND_PICK: usize = 1;
pub(super) const OF_PICK: usize = 2;
pub(super) const GROUP_PICK: usize = 3;
pub(super) const SHARED_PICK: usize = 4;

/// Every kind a parameter may be, in the order the dialog offers them.
pub(super) const KINDS: [Kind; 16] = [
    Kind::Length,
    Kind::Number,
    Kind::Integer,
    Kind::Angle,
    Kind::Area,
    Kind::Volume,
    Kind::Power,
    Kind::Airflow,
    Kind::YesNo,
    Kind::Text,
    Kind::Url,
    Kind::Material,
    Kind::FamilyType,
    Kind::MultilineText,
    Kind::Image,
    Kind::Currency,
];

/// A stored value, as typed for a parameter of `kind`.
pub(super) fn value_text(kind: Kind, v: &Value) -> String {
    match (kind, v) {
        (Kind::YesNo, Value::Bool(b)) => (if *b { "1" } else { "0" }).into(),
        (Kind::Currency, Value::Number(n)) => n.to_string(),
        (_, Value::Number(n)) => n.as_f64().map(|x| format!("{x}")).unwrap_or_default(),
        (_, Value::String(s)) => s.clone(),
        _ => String::new(),
    }
}

/// What was typed for a parameter of `kind`, as the value it stores; none for blank, where a type goes by the family's.
pub(super) fn text_value(kind: Kind, s: &str, who: &str) -> Result<Option<Value>, String> {
    let s = if kind == Kind::MultilineText { s } else { s.trim() };
    if s.is_empty() && kind != Kind::MultilineText {
        return Ok(None);
    }
    Ok(Some(match kind {
        Kind::Material | Kind::Text | Kind::Image | Kind::Url | Kind::FamilyType => json!(s),
        Kind::MultilineText => json!(multiline(s).map_err(|why| format!("{who}: {why}"))?),
        Kind::Currency => json!(Currency::parse(s).map_err(|why| format!("{who}: {why}"))?),
        Kind::YesNo => json!(matches!(s, "1" | "true" | "yes" | "Yes")),
        Kind::Length | Kind::Number | Kind::Angle | Kind::Integer | Kind::Area | Kind::Volume | Kind::Power | Kind::Airflow => {
            json!(s.parse::<f64>().ok().filter(|x| x.is_finite()).ok_or_else(|| tf("{}: `{}` isn't a number", &[who, s]))?)
        }
    }))
}

/// The value a parameter of `kind` starts with, or goes back to when its kind changes.
pub(super) fn default_value(kind: Kind) -> Value {
    match kind {
        Kind::Material | Kind::Text | Kind::MultilineText | Kind::Url => json!(""),
        Kind::FamilyType | Kind::Image => Value::Null,
        Kind::Currency => json!("0.0000"),
        Kind::YesNo => json!(false),
        _ => json!(0.0),
    }
}

/// The heading a parameter of `kind` is listed under when it says none.
pub(super) fn kind_group(kind: Kind) -> Under {
    Parameter { kind, ..Parameter::default() }.group()
}

/// Whether a parameter of `kind` may be a reporting one: it reads a dimension, a length or an angle.
fn can_report(kind: Kind) -> bool {
    matches!(kind, Kind::Length | Kind::Angle)
}

/// A shared parameters file's parameter: its GUID, name, kind and, for a family type, its category.
type Listed = (Guid, String, Kind, Option<Category>);

/// Parameter Properties, for New Parameter (`was` none) or Edit Parameter.
pub(super) struct Editing {
    pub was: Option<String>,
    pub kind: Kind,
    pub instance: bool,
    pub group: Under,
    pub reporting: bool,
    pub of: Option<Category>,
    /// A shared parameter's GUID: one picked from the shared parameters file, or the one it had.
    pub shared: Option<Guid>,
    /// Family parameter or shared parameter.
    pub is_shared: bool,
    /// The shared parameters file read, and what was read of it: each parameter's GUID, name and kind, or why not.
    pub read: Option<(String, Result<Vec<Listed>, String>)>,
}

impl Editing {
    /// New Parameter: a type parameter of length, under Dimensions.
    pub fn new() -> Editing {
        Editing {
            was: None,
            kind: Kind::Length,
            instance: false,
            group: Under::Group(Group::Dimensions),
            reporting: false,
            of: None,
            shared: None,
            is_shared: false,
            read: None,
        }
    }

    /// Edit Parameter: what `p` is now.
    pub fn of(p: &Parameter) -> Editing {
        Editing {
            was: Some(p.name.trim().to_string()),
            kind: p.kind,
            instance: p.instance,
            group: p.group(),
            reporting: p.reporting,
            of: p.of,
            shared: p.shared,
            is_shared: p.shared.is_some(),
            read: None,
        }
    }
}

/// The headings of Revit's, then the family's own: what Group parameter under lists.
fn group_options(family: &Family) -> Vec<Under> {
    let own = Under::listed(family.parameters.iter().map(Parameter::group)).into_iter().filter(|g| matches!(g, Under::Own(_)));
    let mut all: Vec<Under> = Group::ALL.into_iter().map(Under::Group).chain(own).collect();
    all.dedup();
    all
}

/// The page: its rows, over the boxes `edits` holds.
pub(super) fn sections(e: &Editing, edits: &[TextEdit]) -> Vec<Section> {
    let text = |i: usize| edits.get(i).map_or("", |x| x.text.as_str());
    let check = |action: &'static str, arg: usize, label: &str, on: bool, enabled: bool| Cell::Check {
        action,
        arg,
        label: t(label).to_string(),
        on,
        enabled,
    };
    let mut rows = vec![vec![
        check("is_shared", 0, "Family parameter", !e.is_shared, true),
        check("is_shared", 1, "Shared parameter", e.is_shared, true),
    ]];
    if e.is_shared {
        rows.push(vec![
            Cell::text(t("Shared parameters file:"), 170.0),
            Cell::field(FILE, t("Shared parameters file:"), "", 260.0),
            Cell::open("shared_file", 0, t("Browse"), true, &["txt"]),
            Cell::button("read_shared", 0, t("Read"), !text(FILE).trim().is_empty()),
        ]);
        match &e.read {
            Some((_, Ok(_))) => rows.push(vec![Cell::text(t("Parameter:"), 170.0), Cell::Pick { pick: SHARED_PICK, width: 260.0 }]),
            Some((_, Err(why))) => rows.push(vec![Cell::text(why.clone(), 520.0)]),
            None => {}
        }
    }
    // A shared parameter's name and kind are the file's.
    rows.push(vec![
        Cell::text(t("Name:"), 170.0),
        if e.is_shared { Cell::text(text(NAME), 260.0) } else { Cell::field(NAME, t("Name:"), "", 260.0) },
    ]);
    rows.push(vec![
        check("is_instance", 0, "Type", !e.instance, true),
        check("is_instance", 1, "Instance", e.instance, true),
        check("reporting", 0, "Reporting Parameter", e.reporting, can_report(e.kind)),
    ]);
    rows.push(vec![
        Cell::text(t("Type of Parameter:"), 170.0),
        if e.is_shared { Cell::text(t(kind_name(e.kind)), 180.0) } else { Cell::Pick { pick: KIND_PICK, width: 180.0 } },
    ]);
    if e.kind == Kind::FamilyType {
        rows.push(vec![Cell::text(t("Category:"), 170.0), Cell::Pick { pick: OF_PICK, width: 180.0 }]);
    }
    rows.push(vec![Cell::text(t("Group parameter under:"), 170.0), Cell::Pick { pick: GROUP_PICK, width: 180.0 }]);
    rows.push(vec![Cell::text(t("Or a heading of its own:"), 170.0), Cell::field(OWN, t("Or a heading of its own:"), "", 180.0)]);
    vec![Section::new(t("Parameter Properties"), rows)]
}

/// The list `pick` of the page.
pub(super) fn choice(e: &Editing, pick: usize, family: &Family) -> Option<Choice> {
    match pick {
        KIND_PICK => Some(Choice {
            name: t("Type of Parameter").to_string(),
            options: KINDS.iter().map(|k| t(kind_name(*k)).to_string()).collect(),
            current: KINDS.iter().position(|k| *k == e.kind),
        }),
        OF_PICK => Some(Choice {
            name: t("Category").to_string(),
            options: CATEGORIES.iter().map(|c| t(label(*c)).to_string()).collect(),
            current: e.of.and_then(|of| CATEGORIES.iter().position(|c| *c == of)),
        }),
        GROUP_PICK => {
            let all = group_options(family);
            Some(Choice {
                name: t("Group parameter under").to_string(),
                options: all.iter().map(|g| t(g.label()).to_string()).collect(),
                current: all.iter().position(|g| *g == e.group),
            })
        }
        SHARED_PICK => {
            let Some((_, Ok(list))) = &e.read else { return None };
            Some(Choice {
                name: t("Shared parameter").to_string(),
                options: list.iter().map(|(_, name, ..)| name.clone()).collect(),
                current: list.iter().position(|(g, ..)| Some(*g) == e.shared),
            })
        }
        _ => None,
    }
}

/// Choice `option` of list `pick` taken: the page's own state, and the boxes it sets.
pub(super) fn choose(e: &mut Editing, pick: usize, option: usize, family: &Family, edits: &mut [TextEdit]) {
    match pick {
        KIND_PICK => {
            let was = e.kind;
            if let Some(kind) = KINDS.get(option) {
                e.kind = *kind;
                // The group follows the kind while it is the kind's own.
                if e.group == kind_group(was) {
                    e.group = kind_group(*kind);
                }
                e.reporting &= can_report(*kind);
            }
        }
        OF_PICK => e.of = CATEGORIES.get(option).copied(),
        GROUP_PICK => {
            if let Some(group) = group_options(family).into_iter().nth(option) {
                e.group = group;
                if let Some(own) = edits.get_mut(OWN) {
                    own.replace_text(String::new());
                }
            }
        }
        SHARED_PICK => {
            let listed = e.read.as_ref().and_then(|(_, r)| r.as_ref().ok()).and_then(|list| list.get(option)).cloned();
            if let Some((guid, name, kind, of)) = listed {
                (e.shared, e.kind, e.of) = (Some(guid), kind, of);
                if let Some(box_) = edits.get_mut(NAME) {
                    box_.replace_text(name);
                }
            }
        }
        _ => {}
    }
}

/// A button of the page.
pub(super) fn press(e: &mut Editing, action: &str, arg: usize, edits: &[TextEdit]) {
    match action {
        "is_shared" => e.is_shared = arg == 1,
        "is_instance" => e.instance = arg == 1,
        "reporting" => {
            if can_report(e.kind) {
                e.reporting = !e.reporting;
            }
        }
        "read_shared" => read_file(e, edits.get(FILE).map_or("", |x| x.text.as_str())),
        _ => {}
    }
}

/// The shared parameters file at `path` read, and what it lists kept (or why not).
pub(super) fn read_file(e: &mut Editing, path: &str) {
    let path = path.trim();
    if path.is_empty() {
        e.read = None;
        return;
    }
    let read = SharedFile::read(Path::new(path))
        .map(|f| f.parameters.iter().filter_map(|d| d.kind().ok().map(|(kind, of)| (d.guid, d.name.clone(), kind, of))).collect());
    e.read = Some((path.to_string(), read));
}

/// OK: the `family` command's patch that adds the parameter or changes the one edited (renamed wherever it is named), or why it can't be.
pub(super) fn commit(e: &Editing, name_text: &str, own_text: &str, family: &Family) -> Result<Value, String> {
    let name = name_text.trim().to_string();
    if name.is_empty() {
        return Err(t("A parameter needs a name.").to_string());
    }
    if e.is_shared && e.shared.is_none() {
        return Err(t("Pick a parameter of the shared parameters file.").to_string());
    }
    if e.kind == Kind::FamilyType && e.of.is_none() {
        return Err(t("A family type parameter needs the category of the families whose types it picks.").to_string());
    }
    if e.was.as_deref() != Some(name.as_str()) && family.parameters.iter().any(|p| p.name.trim() == name) {
        return Err(tf("The family has a parameter named {} already.", &[&name]));
    }
    // A heading of its own, typed, is the group; the kind's own group is none.
    let group = Under::read(own_text).unwrap_or_else(|| e.group.clone());
    let group = Some(group).filter(|g| *g != kind_group(e.kind));
    let before = e.was.as_ref().and_then(|was| family.parameters.iter().find(|p| p.name.trim() == was.as_str()));
    let kind_changed = before.is_some_and(|p| p.kind != e.kind);
    let mut fields = Map::new();
    fields.insert("name".into(), json!(e.was.clone().unwrap_or_else(|| name.clone())));
    if e.was.as_deref().is_some_and(|was| was != name) {
        fields.insert("rename".into(), json!(name));
    }
    fields.insert("kind".into(), json!(e.kind));
    fields.insert("instance".into(), json!(e.instance));
    fields.insert("group".into(), group.map_or(Value::Null, |g| json!(g)));
    fields.insert("shared".into(), e.shared.filter(|_| e.is_shared).map_or(Value::Null, |g| json!(g)));
    fields.insert("reporting".into(), json!(e.reporting));
    fields.insert("of".into(), e.of.filter(|_| e.kind == Kind::FamilyType).map_or(Value::Null, |c| json!(c)));
    if e.reporting {
        fields.insert("formula".into(), Value::Null);
    }
    // A value typed for another kind starts again from the new kind's, and so do the types' own.
    if e.was.is_none() || kind_changed {
        fields.insert("value".into(), default_value(e.kind));
    }
    let mut patch = Map::new();
    patch.insert("parameter".into(), Value::Object(fields));
    if kind_changed {
        let types: Map<String, Value> = family
            .types
            .keys()
            .map(|ty| {
                let mut gone = Map::new();
                gone.insert(name.clone(), Value::Null);
                (ty.clone(), Value::Object(gone))
            })
            .collect();
        patch.insert("types".into(), Value::Object(types));
    }
    Ok(Value::Object(patch))
}
