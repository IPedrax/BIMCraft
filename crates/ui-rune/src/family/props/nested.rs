//! A nested instance selected (egui's `editor/nested.rs`): its type (any nested family's), Constraints (its Work Plane, X, Y, Offset and
//! Angle, each with "="), Graphics (Visible with "=") and its family's parameters under their groups, each set here (a number, words, or
//! "=" tied to one of the host's) or left as its type has it. An edit is one `nested_instance` patch.

use std::collections::BTreeMap;

use bimcraft_core::family::nested::find;
use bimcraft_core::family::{Expr, Kind as Holds, NestedInstance, Parameter, Under, Val};
use serde_json::{Map, Value, json};

use super::form::host_label;
use super::num::{self, MAX_TYPED, number_text};
use super::{Ctx, Edit, Field, Group, Panel, Row, part, stale, visible_json};
use crate::lang::{t, tf};

/// Every type of every nested family, as the Type list offers them: the family and the type.
pub fn types_of(ctx: &Ctx) -> Vec<(String, String)> {
    ctx.family.nested.iter().flat_map(|n| n.family.types.keys().map(move |ty| (n.name.clone(), ty.clone()))).collect()
}

/// A parameter of the nested family as the instance has it: what the instance sets, else what its type gives it.
fn value_of(inst: &NestedInstance, own: &BTreeMap<String, Val>, name: &str) -> Expr {
    inst.params.get(name).cloned().unwrap_or_else(|| match own.get(name) {
        Some(Val::Number(x)) => Expr::Number(*x),
        Some(Val::Text(s)) => Expr::Formula(s.clone()),
        Some(Val::Currency(amount)) => Expr::Formula(amount.to_string()),
        Some(v @ Val::Choice { .. }) => Expr::Formula(bimcraft_core::family::said_choice(v)),
        Some(Val::Empty) => Expr::Formula(String::new()),
        None => Expr::Number(0.0),
    })
}

fn read_only(kind: Holds) -> bool {
    matches!(kind, Holds::MultilineText | Holds::Image | Holds::Currency)
}

/// The row of one of the nested family's own parameters: words (a material, text or a URL) or a number, tied or not.
fn param_row(ctx: &Ctx, inst: &NestedInstance, own: &BTreeMap<String, Val>, p: &Parameter) -> Row {
    let field = Field::NestedParam(p.name.clone());
    let value = value_of(inst, own, &p.name);
    if !p.kind.text() {
        return ctx.number(&p.name, field, &value, p.kind, None).named(&p.name);
    }
    let words = match &value {
        Expr::Formula(s) => s.clone(),
        Expr::Number(x) => number_text(*x),
    };
    let bound = ctx.bound(&value, p.kind);
    let row = if bound {
        let held = match ctx.values.get(words.trim()) {
            Some(Val::Text(m)) => m.clone(),
            _ => words.clone(),
        };
        Row::read(&p.name, held)
    } else if p.kind == Holds::Material {
        let current = ctx.materials.iter().position(|m| *m == words);
        Row::choice(field.clone(), &p.name, current, ctx.materials.clone())
    } else {
        Row::text(field.clone(), &p.name, words)
    };
    row.named(&p.name).tied(field, p.kind, bound)
}

pub fn panel(ctx: &Ctx, i: usize) -> Option<Panel> {
    let inst = ctx.family.nested_instances.get(i)?;
    let types = types_of(ctx);
    let now = types.iter().position(|(f, ty)| *f == inst.family && *ty == inst.type_name);
    let shown = format!("{} : {}", inst.family, inst.type_name);
    let mut kind = Row::choice(Field::NestedType, "Type", now, types.iter().map(|(f, ty)| format!("{f} : {ty}")).collect());
    kind.shown = shown.clone();
    let constraints = vec![
        kind,
        Row::read("Work Plane", host_label(ctx, &inst.host)),
        ctx.number("X", Field::NestedX, &inst.at[0], Holds::Length, None),
        ctx.number("Y", Field::NestedY, &inst.at[1], Holds::Length, None),
        ctx.number("Offset", Field::NestedOffset, &inst.offset, Holds::Length, None),
        ctx.number("Angle", Field::NestedAngle, &inst.angle, Holds::Angle, None),
    ];
    let graphics = vec![ctx.visible(Field::NestedVisible, inst.visible.as_ref())];
    let mut groups = vec![Group::new("Constraints", constraints), Group::new("Graphics", graphics)];
    // Its family's parameters, as Revit lists a nested instance's: under their groups, those that may be set from here.
    if let Some(n) = find(&ctx.family.nested, &inst.family) {
        let own = n.family.values(&inst.type_name, &BTreeMap::new()).unwrap_or_default();
        let evaluated =
            n.family.parameters.iter().any(|p| read_only(p.kind)).then(|| ctx.family.nested_values(&[inst.guid], &ctx.values)).flatten();
        for under in Under::listed(n.family.parameters.iter().map(Parameter::group)) {
            let rows: Vec<Row> = n
                .family
                .parameters
                .iter()
                .filter(|p| p.group() == under && p.formula.is_none() && !p.reporting && p.kind != Holds::FamilyType)
                .map(|p| {
                    if read_only(p.kind) {
                        let shown = match evaluated.as_ref().and_then(|(_, values)| values.get(&p.name)) {
                            Some(Val::Text(words)) => words.clone(),
                            Some(Val::Currency(amount)) => amount.to_string(),
                            _ => String::new(),
                        };
                        Row::read(&p.name, shown).named(&p.name)
                    } else {
                        param_row(ctx, inst, &own, p)
                    }
                })
                .collect();
            if !rows.is_empty() {
                groups.push(Group { key: under.label().to_string(), name: t(under.label()).to_string(), rows });
            }
        }
    }
    Some(Panel { heading: shown, groups, notes: Vec::new() })
}

/// What instance `inst` holds in an expression `field`: a parameter it does not set is what its type gives it.
pub fn expr(ctx: &Ctx, inst: &NestedInstance, field: &Field) -> Option<Expr> {
    match field {
        Field::NestedX => inst.at.first().cloned(),
        Field::NestedY => inst.at.get(1).cloned(),
        Field::NestedOffset => Some(inst.offset.clone()),
        Field::NestedAngle => Some(inst.angle.clone()),
        Field::NestedVisible => Some(inst.visible.clone().unwrap_or(Expr::Number(1.0))),
        Field::NestedParam(name) => {
            let own = find(&ctx.family.nested, &inst.family).and_then(|n| n.family.values(&inst.type_name, &BTreeMap::new()).ok());
            Some(value_of(inst, &own.unwrap_or_default(), name))
        }
        _ => None,
    }
}

/// The `nested_instance` patch that gives expression `field` of `inst` the value `e`; a Visible given a number is a tick.
pub fn expr_patch(inst: &NestedInstance, field: &Field, e: Expr) -> Result<Value, String> {
    let fields = match field {
        Field::NestedX | Field::NestedY => {
            let k = usize::from(*field == Field::NestedY);
            let mut at = inst.at.clone();
            *at.get_mut(k).ok_or_else(stale)? = e;
            json!({"at": at})
        }
        Field::NestedOffset => json!({"offset": num::json(&e)}),
        Field::NestedAngle => json!({"angle": num::json(&e)}),
        Field::NestedVisible => match &e {
            Expr::Number(x) => json!({"visible": visible_json(*x != 0.0)}),
            _ => json!({"visible": num::json(&e)}),
        },
        Field::NestedParam(name) => json!({"params": { name: num::json(&e) }}),
        _ => return Err(stale()),
    };
    Ok(json!({"nested_instance": part(inst.id, inst.guid, fields)?}))
}

/// The patch an edit of a nested instance's row makes.
pub fn patch(ctx: &Ctx, i: usize, field: &Field, edit: Edit) -> Result<Value, String> {
    let inst = ctx.family.nested_instances.get(i).ok_or_else(stale)?;
    let kind_of = |name: &str| {
        find(&ctx.family.nested, &inst.family).and_then(|n| n.family.parameters.iter().find(|p| p.name == name)).map(|p| p.kind)
    };
    match (field, edit) {
        (Field::NestedType, Edit::Choice(k)) => {
            let types = types_of(ctx);
            let (family, ty) = types.get(k).ok_or_else(stale)?;
            let mut fields = Map::new();
            fields.insert("family".into(), json!(family));
            fields.insert("type".into(), json!(ty));
            // Another family's: what it set of the one before that this one hasn't goes.
            if *family != inst.family
                && let Some(n) = find(&ctx.family.nested, family)
            {
                let gone: Map<String, Value> = inst
                    .params
                    .keys()
                    .filter(|k| !n.family.parameters.iter().any(|p| p.name == **k))
                    .map(|k| (k.clone(), Value::Null))
                    .collect();
                if !gone.is_empty() {
                    fields.insert("params".into(), Value::Object(gone));
                }
            }
            Ok(json!({"nested_instance": part(inst.id, inst.guid, Value::Object(fields))?}))
        }
        (Field::NestedX | Field::NestedY | Field::NestedOffset, Edit::Text(s)) => {
            expr_patch(inst, field, Expr::Number(num::typed(Holds::Length, s, ctx.units)?))
        }
        (Field::NestedAngle, Edit::Text(s)) => expr_patch(inst, field, Expr::Number(num::typed(Holds::Angle, s, ctx.units)?)),
        (Field::NestedVisible, Edit::Check(on)) => expr_patch(inst, field, Expr::Number(f64::from(u8::from(on)))),
        (Field::NestedParam(name), Edit::Text(s)) => match kind_of(name) {
            Some(kind) if read_only(kind) => Err(stale()),
            Some(kind) if kind.text() && s.chars().count() <= MAX_TYPED => expr_patch(inst, field, Expr::Formula(s.trim().to_string())),
            Some(kind) if kind.text() => Err(tf("`{}` is too long", &["…"])),
            Some(kind) => expr_patch(inst, field, Expr::Number(num::typed(kind, s, ctx.units)?)),
            None => Err(stale()),
        },
        (Field::NestedParam(name), Edit::Choice(k)) => {
            let material = ctx.materials.get(k).ok_or_else(stale)?;
            if kind_of(name) != Some(Holds::Material) {
                return Err(stale());
            }
            expr_patch(inst, field, Expr::Formula(material.clone()))
        }
        _ => Err(stale()),
    }
}
