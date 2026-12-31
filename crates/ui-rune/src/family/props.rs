//! Slice 4: the Properties palette of a family document, with no window (egui's `editor/extrusion.rs`, `options.rs`, `association.rs`,
//! `connectors.rs`, `nested.rs` and the Properties part of `document.rs`). What is selected alone says which rows it has, as Revit's
//! palette shows only what is selected: nothing, the family's own (Identity Data, Other); a form (Constraints, Graphics, Materials and
//! Finishes, Identity Data); a symbol, a reference plane or line, a dimension, a connector or a nested instance; several, only how many.
//! A row is data (`Row`: its label, its text and the `Editor` it takes, and the "=" of Associate Family Parameter where it has one), and
//! an edit of it (`Edit`) is one `family` command's patch (`patch`), which the document runs as one step of its own history. Rune's
//! fields commit on Enter, so no half-typed number or formula ever reaches the draft: egui's text drafts are not needed.
//!
//! - `own.rs`: the family's own rows. `form.rs`, `symbol.rs`, `plane.rs`, `connector.rs`, `nested.rs`: the rows of each part and the patch
//!   each edit makes. `associate.rs`: Associate Family Parameter. `browser.rs`: the Forms and Symbols browser's lists, and what moves,
//!   selects and deletes there. `num.rs`: numbers and formulas as a row types them.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use bimcraft_core::family::{Category, Expr, Family, Kind as Holds, Val};
use bimcraft_core::ids::{Guid, Id};
use bimcraft_core::model::Model;
use bimcraft_core::units::Units;
use rune::TextEdit;
use serde_json::{Map, Value, json};

use super::FamilyDoc;
use super::select::{Picked, Selection};
use crate::lang::{t, tf};

pub mod associate;
pub mod browser;
pub mod connector;
pub mod form;
pub mod nested;
pub mod num;
pub mod own;
pub mod plane;
pub mod symbol;

#[cfg(test)]
mod tests;

pub use associate::Associating;
use num::{shown as show_num, slug, worth};

/// What a row is, so that an edit of it can be applied to what is selected: no index is held, because a row exists only for what is
/// selected alone (or for the family when nothing is).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Field {
    // The family's own: Identity Data and Other.
    Name,
    WorkPlaneBased,
    AlwaysVertical,
    CutWithVoids,
    Shared,
    RoomPoint,
    Room(usize),
    CutInViews,
    ByCategory,
    OmniNumber,
    OmniTitle,
    DefaultElevation,
    // A form.
    FormFrom,
    FormTo,
    FormDepth,
    FormVisible,
    FormMaterial,
    FormSolid,
    FormCuts,
    // A symbol.
    SymbolPoints,
    SymbolCentre(usize),
    SymbolRadius,
    SymbolFrom,
    SymbolTo,
    SymbolText,
    SymbolAlign,
    SymbolVisible,
    SymbolSub,
    // A reference plane.
    PlaneName,
    DefinesOrigin,
    // A connector.
    ConnectorName,
    ConnectorSystem,
    ConnectorDomain,
    ConnectorFlow,
    ConnectorSize,
    ConnectorAt(usize),
    ConnectorDirection(usize),
    ConnectorPoles,
    ConnectorVoltage,
    ConnectorLoad,
    ConnectorFactor,
    ConnectorClass,
    // A nested instance.
    NestedType,
    NestedX,
    NestedY,
    NestedOffset,
    NestedAngle,
    NestedVisible,
    NestedParam(String),
}

/// What a field belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    Family,
    Form,
    Symbol,
    Plane,
    Connector,
    Nested,
}

impl Field {
    /// The key its row is told apart by in a panel and in the window.
    pub fn key(&self) -> String {
        slug(&format!("{self:?}"))
    }

    /// What it is a field of: the family, or the kind of part that has to be selected for it to mean anything.
    pub fn owner(&self) -> Owner {
        use Field::*;
        match self {
            Name | WorkPlaneBased | AlwaysVertical | CutWithVoids | Shared | RoomPoint | Room(_) | CutInViews | ByCategory | OmniNumber
            | OmniTitle | DefaultElevation => Owner::Family,
            FormFrom | FormTo | FormDepth | FormVisible | FormMaterial | FormSolid | FormCuts => Owner::Form,
            SymbolPoints | SymbolCentre(_) | SymbolRadius | SymbolFrom | SymbolTo | SymbolText | SymbolAlign | SymbolVisible
            | SymbolSub => Owner::Symbol,
            PlaneName | DefinesOrigin => Owner::Plane,
            ConnectorName
            | ConnectorSystem
            | ConnectorDomain
            | ConnectorFlow
            | ConnectorSize
            | ConnectorAt(_)
            | ConnectorDirection(_)
            | ConnectorPoles
            | ConnectorVoltage
            | ConnectorLoad
            | ConnectorFactor
            | ConnectorClass => Owner::Connector,
            NestedType | NestedX | NestedY | NestedOffset | NestedAngle | NestedVisible | NestedParam(_) => Owner::Nested,
        }
    }
}

/// What an edit of a row says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Edit<'a> {
    /// What was typed.
    Text(&'a str),
    Check(bool),
    /// The place of the option picked.
    Choice(usize),
}

/// A button a row holds, which opens a dialog of the document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    /// Family Element Visibility Settings of the form or symbol selected.
    Visibility,
}

/// How a row is edited.
#[derive(Clone, Debug, PartialEq)]
pub enum Editor {
    /// Shown, not changed here.
    Read,
    /// A box, committed with Enter.
    Text(Field),
    Check(Field, bool),
    /// A list: the option now in force, if one is, and the words of each.
    Choice(Field, Option<usize>, Vec<String>),
    Press(Press),
}

/// Revit's "=" at the end of a row: Associate Family Parameter for the row's `field`, which holds a `holds`; `bound` while it is tied to
/// a parameter.
#[derive(Clone, Debug, PartialEq)]
pub struct Tie {
    pub field: Field,
    pub holds: Holds,
    pub bound: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub key: String,
    /// In the interface's language.
    pub label: String,
    /// The text a box starts from, or a list or a read-only row says.
    pub shown: String,
    pub editor: Editor,
    pub tie: Option<Tie>,
}

impl Row {
    pub fn read(label: &str, shown: impl Into<String>) -> Row {
        Row { key: slug(label), label: t(label).to_string(), shown: shown.into(), editor: Editor::Read, tie: None }
    }

    pub fn text(field: Field, label: &str, shown: impl Into<String>) -> Row {
        Row { key: field.key(), label: t(label).to_string(), shown: shown.into(), editor: Editor::Text(field), tie: None }
    }

    pub fn check(field: Field, label: &str, on: bool) -> Row {
        Row { key: field.key(), label: t(label).to_string(), shown: yes_no(on), editor: Editor::Check(field, on), tie: None }
    }

    /// A list of `options` (their words) with the one at `current` in force.
    pub fn choice(field: Field, label: &str, current: Option<usize>, options: Vec<String>) -> Row {
        let shown = current.and_then(|i| options.get(i).cloned()).unwrap_or_default();
        Row { key: field.key(), label: t(label).to_string(), shown, editor: Editor::Choice(field, current, options), tie: None }
    }

    pub fn press(label: &str, shown: &str, press: Press) -> Row {
        Row { key: slug(label), label: t(label).to_string(), shown: t(shown).to_string(), editor: Editor::Press(press), tie: None }
    }

    /// The row labelled `name` as it is: a parameter's name is the user's, so `t` must not translate it.
    pub fn named(mut self, name: &str) -> Row {
        self.label = name.to_string();
        self
    }

    /// The row told apart by `field`'s key, as every row of a field is, whether it can be typed in or shows what a formula comes to.
    pub fn keyed(mut self, field: &Field) -> Row {
        self.key = field.key();
        self
    }

    /// The row with the "=" of Associate Family Parameter at its end, keyed by its field.
    pub fn tied(mut self, field: Field, holds: Holds, bound: bool) -> Row {
        self.key = field.key();
        self.tie = Some(Tie { field, holds, bound });
        self
    }
}

/// Yes or no, in the interface's language.
pub fn yes_no(on: bool) -> String {
    t(if on { "Yes" } else { "No" }).to_string()
}

/// A group of rows under a header, as Revit's palette has them.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    /// The English name, which what is folded is kept by.
    pub key: String,
    pub name: String,
    pub rows: Vec<Row>,
}

impl Group {
    pub fn new(key: &str, rows: Vec<Row>) -> Group {
        Group { key: key.to_string(), name: t(key).to_string(), rows }
    }
}

/// What the palette shows: what it is about (Revit's type selector), its groups, and what is said under them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Panel {
    pub heading: String,
    pub groups: Vec<Group>,
    pub notes: Vec<String>,
}

impl Panel {
    /// The row under `key`.
    pub fn row(&self, key: &str) -> Option<&Row> {
        self.rows().find(|r| r.key == key)
    }

    pub fn rows(&self) -> impl Iterator<Item = &Row> {
        self.groups.iter().flat_map(|g| g.rows.iter())
    }

    /// The palette of the document: what is selected alone says what it shows; several, how many; nothing, the family itself.
    pub fn of(doc: &FamilyDoc, project: &Model) -> Panel {
        let Some(family) = doc.family() else { return Panel::default() };
        let ctx = Ctx::new(doc, family, project);
        let made = match doc.selection.items() {
            [] => Some(own::panel(&ctx, doc)),
            [one] => match *one {
                Picked::Form(i) => form::panel(&ctx, i),
                Picked::Symbol(i) => symbol::panel(&ctx, i),
                Picked::Plane(g) => plane::panel(&ctx, g),
                Picked::Line(g) => plane::line_panel(&ctx, g),
                // Found by its id alone here: this window has no tool for one yet.
                Picked::ModelLine(_) => None,
                Picked::Dimension(g) => plane::dimension_panel(&ctx, g),
                Picked::Connector(i) => connector::panel(&ctx, i),
                Picked::Nested(i) => nested::panel(&ctx, i),
            },
            many => Some(Panel { heading: tf("Multi-Select ({})", &[&many.len().to_string()]), ..Panel::default() }),
        };
        made.unwrap_or_default()
    }
}

/// What the rows of a panel are made from: the family, the values of the type previewed, the project's units and materials.
pub struct Ctx<'a> {
    pub family: &'a Family,
    pub values: BTreeMap<String, Val>,
    pub units: Units,
    pub materials: Vec<String>,
}

impl<'a> Ctx<'a> {
    pub fn new(doc: &FamilyDoc, family: &'a Family, project: &Model) -> Ctx<'a> {
        let values = family.values(&doc.preview_type(), &BTreeMap::new()).unwrap_or_default();
        Ctx { family, values, units: project.units, materials: project.materials.keys().cloned().collect() }
    }

    /// Whether `name` is a parameter of the family that holds a `holds`: what a row may be tied to.
    pub fn is_param(&self, name: &str, holds: Holds) -> bool {
        self.family.parameters.iter().any(|p| p.name.trim() == name.trim() && p.kind == holds)
    }

    /// Whether `e` names a parameter of `holds`: the row is tied to it.
    pub fn bound(&self, e: &Expr, holds: Holds) -> bool {
        matches!(e, Expr::Formula(f) if self.is_param(f, holds))
    }

    pub fn category(&self) -> Category {
        self.family.category
    }

    /// A row of a number (`holds` a length, shown in the project's units; else as it is) with Revit's "=" at its end: a number is typed;
    /// tied to a parameter or worked out by a formula, it shows what that comes to and takes no typing, as one a dimension sets
    /// (`driven`) does, which has no "=" either.
    pub fn number(&self, label: &str, field: Field, e: &Expr, holds: Holds, driven: Option<f64>) -> Row {
        if let Some(x) = driven {
            return Row::read(label, show_num(holds, x, self.units)).keyed(&field);
        }
        let row = match e {
            Expr::Number(x) => Row::text(field.clone(), label, show_num(holds, *x, self.units)),
            Expr::Formula(_) => {
                Row::read(label, worth(e, &self.values).map_or_else(|| "?".to_string(), |x| show_num(holds, x, self.units)))
            }
        };
        row.tied(field, holds, self.bound(e, holds))
    }

    /// A Visible row: a tick, tied to a yes/no parameter with "=", which then shows what the type previewed comes to.
    pub fn visible(&self, field: Field, e: Option<&Expr>) -> Row {
        let on = shows(e, &self.values);
        let tied = e.is_some_and(|e| self.bound(e, Holds::YesNo));
        let row = match e {
            Some(Expr::Formula(name)) if tied => Row::read("Visible", format!("{} ({})", yes_no(on), name.trim())),
            Some(Expr::Formula(_)) => Row::read("Visible", yes_no(on)),
            _ => Row::check(field.clone(), "Visible", on),
        };
        row.tied(field, Holds::YesNo, tied)
    }
}

/// Whether a form or a symbol (or an instance) whose Visible is `e` shows with `values`: unless it says otherwise, it does.
pub fn shows(e: Option<&Expr>, values: &BTreeMap<String, Val>) -> bool {
    e.is_none_or(|e| worth(e, values).is_some_and(|x| x != 0.0))
}

/// What a Visible tick comes to as the part's own `visible`: shown is none, hidden is 0.
pub fn visible_json(on: bool) -> Value {
    if on { Value::Null } else { json!(0) }
}

/// `{guid | id, …fields}`: a patch of one part of the family. Why not, for a part that has neither yet.
pub fn part(id: Id, guid: Guid, fields: Value) -> Result<Value, String> {
    let mut map = match fields {
        Value::Object(m) => m,
        _ => Map::new(),
    };
    if !guid.is_nil() {
        map.insert("guid".into(), json!(guid));
    } else if !bimcraft_core::ids::unset(&id) {
        map.insert("id".into(), json!(id));
    } else {
        return Err(t("It has no id yet: apply what is open first").to_string());
    }
    Ok(Value::Object(map))
}

/// Why an edit cannot be applied: what it is for is no longer what is selected.
pub fn stale() -> String {
    t("That is no longer what is selected").to_string()
}

/// The `family` patch an edit of `field` comes to, for what the document has selected alone (or for the family, with nothing
/// selected); why not, when it comes to none.
pub fn patch(doc: &FamilyDoc, project: &Model, field: &Field, edit: Edit) -> Result<Value, String> {
    let family = doc.family().ok_or_else(|| t("The document has no family.").to_string())?;
    let ctx = Ctx::new(doc, family, project);
    let one = doc.selection.only();
    match (field.owner(), one) {
        (Owner::Family, None) => own::patch(&ctx, field, edit),
        (Owner::Form, Some(Picked::Form(i))) => form::patch(&ctx, i, field, edit),
        (Owner::Symbol, Some(Picked::Symbol(i))) => symbol::patch(&ctx, i, field, edit),
        (Owner::Plane, Some(Picked::Plane(g))) => plane::patch(&ctx, g, field, edit),
        (Owner::Connector, Some(Picked::Connector(i))) => connector::patch(&ctx, i, field, edit),
        (Owner::Nested, Some(Picked::Nested(i))) => nested::patch(&ctx, i, field, edit),
        _ => Err(stale()),
    }
}

/// An expression row's field read: what the form, symbol or nested instance selected holds there; none for a field that is no
/// expression. Associate Family Parameter reads what a row came to from it.
pub fn expr_of(ctx: &Ctx, one: Picked, field: &Field) -> Option<Expr> {
    match one {
        Picked::Form(i) => form::expr(ctx.family.forms.get(i)?, field),
        Picked::Symbol(i) => symbol::expr(ctx.family.symbols.get(i)?, field),
        Picked::Nested(i) => nested::expr(ctx, ctx.family.nested_instances.get(i)?, field),
        _ => None,
    }
}

/// The patch that gives an expression field its new value `e`, for the part selected.
pub fn expr_patch(family: &Family, one: Picked, field: &Field, e: Expr) -> Result<Value, String> {
    match one {
        Picked::Form(i) => form::expr_patch(family.forms.get(i).ok_or_else(stale)?, field, e),
        Picked::Symbol(i) => symbol::expr_patch(family.symbols.get(i).ok_or_else(stale)?, field, e),
        Picked::Nested(i) => nested::expr_patch(family.nested_instances.get(i).ok_or_else(stale)?, field, e),
        _ => Err(stale()),
    }
}

/// What a panel was made from: it is made again when the draft is another `Arc`, the selection or the type previewed is another, or the
/// project (its units and materials) changed.
struct Seen {
    draft: Arc<Model>,
    project: Arc<Model>,
    selection: Selection,
    type_name: String,
}

impl Seen {
    fn of(doc: &FamilyDoc, project: &Arc<Model>) -> Seen {
        Seen {
            draft: Arc::clone(doc.model()),
            project: Arc::clone(project),
            selection: doc.selection.clone(),
            type_name: doc.preview_type(),
        }
    }

    fn same(&self, other: &Seen) -> bool {
        Arc::ptr_eq(&self.draft, &other.draft)
            && Arc::ptr_eq(&self.project, &other.project)
            && self.selection == other.selection
            && self.type_name == other.type_name
    }
}

/// A box of the palette with the text being typed into it, and the text its row showed when it was made: a row that shows another text
/// (the draft changed) starts a box over.
pub struct Typed {
    pub key: String,
    pub shown: String,
    pub edit: TextEdit,
}

/// What a document keeps of its Properties palette: the panel, a box for each of its text rows, what is folded and which list is open,
/// why the last edit was refused, and Associate Family Parameter while it is open.
#[derive(Default)]
pub struct Props {
    pub panel: Panel,
    pub fields: Vec<Typed>,
    /// The groups folded, by their English name.
    pub folded: BTreeSet<String>,
    /// The row whose list is open, by its key.
    pub open: Option<String>,
    pub refusal: Option<String>,
    pub associating: Option<Associating>,
    seen: Option<Seen>,
}

impl Props {
    /// The panel and its boxes made again when what they are made from changed. True when they were.
    pub fn sync(doc: &mut FamilyDoc, project: &Arc<Model>) -> bool {
        let now = Seen::of(doc, project);
        if doc.props.seen.as_ref().is_some_and(|seen| seen.same(&now)) {
            return false;
        }
        let panel = Panel::of(doc, project);
        let props = &mut doc.props;
        let mut kept = std::mem::take(&mut props.fields);
        // A box whose row shows what it showed keeps what was typed; the others start over.
        props.fields = panel
            .rows()
            .filter(|r| matches!(r.editor, Editor::Text(_)))
            .map(|r| match kept.iter().position(|f| f.key == r.key && f.shown == r.shown) {
                Some(at) => kept.swap_remove(at),
                None => Typed { key: r.key.clone(), shown: r.shown.clone(), edit: TextEdit::new(r.shown.clone()) },
            })
            .collect();
        // A selection of something else leaves no list open and no refusal said.
        if props.seen.as_ref().is_none_or(|seen| seen.selection != now.selection) {
            props.open = None;
            props.refusal = None;
        }
        props.panel = panel;
        props.seen = Some(now);
        true
    }

    /// The box of row `key`, if it has one.
    pub fn field(&self, key: &str) -> Option<usize> {
        self.fields.iter().position(|f| f.key == key)
    }
}
