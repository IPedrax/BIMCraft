//! Revit's "=" on a row: Associate Family Parameter (egui's `editor/association.rs` and `adaptive_editor::associate`). The dialog lists the
//! family's parameters that hold what the row does, `<None>`, and New Parameter, which asks a name and whether the type or each instance has
//! its own. OK ties the row to the one chosen, or with `<None>` unties it, keeping what it came to. Tying is one `family` command, a new
//! parameter in the same one, so a single Undo takes both back.

use bimcraft_core::family::{Expr, Family, Kind as Holds, Val};
use bimcraft_core::model::Model;
use rune::TextEdit;
use serde_json::{Value, json};

use super::num::{number_text, worth};
use super::{Ctx, Field, Tie, expr_of, expr_patch, part, shows, stale};
use crate::family::FamilyDoc;
use crate::family::select::Picked;
use crate::lang::tf;

/// Associate Family Parameter, open on `field` (its row is `label`, holding a `holds`): the parameter chosen (none: `<None>`) and, while
/// New Parameter's page is up, whether the new parameter is each instance's, and its name.
pub struct Associating {
    pub field: Field,
    pub label: String,
    pub holds: Holds,
    pub chosen: Option<String>,
    /// New Parameter's page: whether each instance has its own parameter.
    pub new: Option<bool>,
    pub name: TextEdit,
    /// Why OK was refused, said inside the dialog.
    pub error: Option<String>,
}

/// The family's parameters that hold what a row of `holds` does: what it may be tied to.
pub fn choices(family: &Family, holds: Holds) -> Vec<String> {
    family.parameters.iter().filter(|p| p.kind == holds).map(|p| p.name.trim().to_string()).collect()
}

/// What a parameter holds, as Revit's Parameter type says it.
pub fn kind_name(kind: Holds) -> &'static str {
    match kind {
        Holds::Length => "Length",
        Holds::Number => "Number",
        Holds::Angle => "Angle",
        Holds::YesNo => "Yes/No",
        Holds::Material => "Material",
        Holds::Text => "Text",
        Holds::MultilineText => bimcraft_i18n::msg!("Multiline Text"),
        Holds::Image => bimcraft_i18n::msg!("Image"),
        Holds::Currency => bimcraft_i18n::msg!("Currency"),
        Holds::Integer => "Integer",
        Holds::Area => "Area",
        Holds::Volume => "Volume",
        Holds::Power => "Power",
        Holds::Airflow => "Airflow",
        Holds::Url => "URL",
        Holds::FamilyType => "Family Type",
    }
}

/// The words a row of words comes to: a parameter's, when it names one that holds words, else as it is.
fn words(ctx: &Ctx, text: &str) -> String {
    match ctx.values.get(text.trim()) {
        Some(Val::Text(m)) => m.clone(),
        _ => text.to_string(),
    }
}

/// The words of expression `e`, a row of words.
fn expr_words(ctx: &Ctx, e: &Expr) -> String {
    match e {
        Expr::Formula(s) => words(ctx, s),
        Expr::Number(x) => number_text(*x),
    }
}

/// The form selected's material, as typed: a material's name or a parameter's.
fn material_of(ctx: &Ctx, one: Picked) -> Option<String> {
    match one {
        Picked::Form(i) => ctx.family.forms.get(i).map(|f| f.material.trim().to_string()),
        _ => None,
    }
}

/// The parameter row `field` is tied to now, if it is.
fn tied_to(ctx: &Ctx, one: Picked, field: &Field) -> Option<String> {
    if *field == Field::FormMaterial {
        return material_of(ctx, one);
    }
    match expr_of(ctx, one, field)? {
        Expr::Formula(f) => Some(f.trim().to_string()),
        Expr::Number(_) => None,
    }
}

impl Associating {
    /// Open on the row of `tie` (labelled `label`) of what is selected: tied already to a parameter, that one is chosen.
    pub fn open(ctx: &Ctx, one: Picked, tie: &Tie, label: &str) -> Associating {
        let chosen = tied_to(ctx, one, &tie.field).filter(|n| ctx.is_param(n, tie.holds));
        Associating {
            field: tie.field.clone(),
            label: label.to_string(),
            holds: tie.holds,
            chosen,
            new: None,
            name: TextEdit::new(""),
            error: None,
        }
    }
}

/// What the row comes to now, as a parameter's `value`: a number, a yes or no as 1 or 0, or words; none where it comes to nothing.
fn value_now(ctx: &Ctx, one: Picked, field: &Field, holds: Holds) -> Value {
    if *field == Field::FormMaterial {
        return material_of(ctx, one).map_or(Value::Null, |m| json!(words(ctx, &m)));
    }
    let Some(e) = expr_of(ctx, one, field) else { return Value::Null };
    match holds {
        Holds::Material | Holds::Text | Holds::Url => json!(expr_words(ctx, &e)),
        Holds::YesNo => json!(f64::from(u8::from(shows(Some(&e), &ctx.values)))),
        _ => worth(&e, &ctx.values).map_or(Value::Null, |x| json!(x)),
    }
}

/// The patch that ties the row to parameter `chosen`, or with none unties it, the row keeping what it came to.
fn tie_patch(ctx: &Ctx, one: Picked, field: &Field, holds: Holds, chosen: Option<&str>) -> Result<Value, String> {
    if *field == Field::FormMaterial {
        let Picked::Form(i) = one else { return Err(stale()) };
        let f = ctx.family.forms.get(i).ok_or_else(stale)?;
        let material = match chosen {
            Some(name) => name.to_string(),
            None => words(ctx, &f.material),
        };
        return Ok(json!({"form": part(f.id, f.guid, json!({"material": material}))?}));
    }
    let now = expr_of(ctx, one, field).ok_or_else(stale)?;
    let e = match (chosen, holds) {
        (Some(name), _) => Expr::Formula(name.to_string()),
        (None, Holds::Material | Holds::Text | Holds::Url) => Expr::Formula(expr_words(ctx, &now)),
        (None, Holds::YesNo) => Expr::Number(f64::from(u8::from(shows(Some(&now), &ctx.values)))),
        (None, _) => Expr::Number(worth(&now, &ctx.values).unwrap_or(0.0)),
    };
    expr_patch(ctx.family, one, field, e)
}

/// OK: the patch that ties the row, or on New Parameter's page adds the parameter (starting from what the row comes to) and ties the row
/// to it. Why not, in words, which the dialog says.
pub fn ok(doc: &FamilyDoc, project: &Model, a: &Associating) -> Result<Value, String> {
    let family = doc.family().ok_or_else(stale)?;
    let ctx = Ctx::new(doc, family, project);
    let one = doc.selection.only().ok_or_else(stale)?;
    let Some(instance) = a.new else { return tie_patch(&ctx, one, &a.field, a.holds, a.chosen.as_deref()) };
    let name = a.name.text.trim().to_string();
    if !bimcraft_core::family::nameable(&name) {
        return Err(tf("`{}` is not a name a parameter can have", &[&name]));
    }
    if family.parameters.iter().any(|p| p.name.trim() == name) {
        return Err(tf("The family has a parameter named {} already.", &[&name]));
    }
    let value = value_now(&ctx, one, &a.field, a.holds);
    let mut patch = tie_patch(&ctx, one, &a.field, a.holds, Some(&name))?;
    if let Some(fields) = patch.as_object_mut() {
        fields.insert("parameter".into(), json!({"name": name, "kind": a.holds, "instance": instance, "value": value}));
    }
    Ok(patch)
}
