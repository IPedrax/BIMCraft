//! A plan symbol selected (egui's `symbol_properties`): what it is drawn from, each number with "=" (Constraints), Visible with "=", the
//! subcategory it is drawn in and its Detail Levels (Graphics). Symbols are drawn in plan only, so they have no shape in the family's
//! views to drag: their numbers are typed here. An edit is one `symbol` patch.

use bimcraft_core::family::{Align, Expr, Kind as Holds, Symbol};
use serde_json::{Value, json};

use super::num::{self, MAX_TYPED, expr_text, free, split_top};
use super::{Ctx, Edit, Field, Group, Panel, Press, Row, part, stale, visible_json};
use crate::lang::{t, tf};

/// What a symbol is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Line,
    Arc,
    Curve,
    Text,
    Dot,
}

pub fn kind_of(y: &Symbol) -> Kind {
    if y.arc.is_some() {
        Kind::Arc
    } else if y.curve.is_some() {
        Kind::Curve
    } else if y.text.is_some() {
        Kind::Text
    } else if y.dot.is_some() {
        Kind::Dot
    } else {
        Kind::Line
    }
}

/// The name Properties and the browser give symbol `i`.
pub fn name(i: usize, y: &Symbol) -> String {
    let what = match kind_of(y) {
        Kind::Arc => t("Symbolic Arc"),
        Kind::Curve if y.curve.as_ref().is_some_and(|c| c.points().is_some()) => t("Symbolic Spline"),
        Kind::Curve => t("Symbolic Ellipse"),
        Kind::Text => t("Text"),
        Kind::Dot => t("Dot"),
        Kind::Line => t("Symbolic Line"),
    };
    format!("{}. {what}", i + 1)
}

/// A line's points as one box has them: `x, y; x, y`.
pub fn points_text(line: &[[Expr; 2]]) -> String {
    line.iter().map(|[a, b]| format!("{}, {}", expr_text(a), expr_text(b))).collect::<Vec<_>>().join("; ")
}

/// What was typed as a line's points: one `x, y` to a part (a new line parts them too), each a number or a formula.
pub fn points(s: &str) -> Result<Vec<[Expr; 2]>, String> {
    if s.chars().count() > MAX_TYPED * 4 {
        return Err(tf("`{}` is too long", &["…"]));
    }
    s.split([';', '\n'])
        .filter(|l| !l.trim().is_empty())
        .enumerate()
        .map(|(i, l)| match split_top(l).as_slice() {
            [a, b] => Ok([free(a)?, free(b)?]),
            _ => Err(tf("corner {}: each corner is `x, y`", &[&(i + 1).to_string()])),
        })
        .collect()
}

/// An arc's or a dot's centre, or a label's point.
fn centre_of(y: &Symbol) -> Option<[Expr; 2]> {
    match kind_of(y) {
        Kind::Arc => y.arc.as_ref().map(|c| c.centre.clone()),
        Kind::Text => y.text.as_ref().map(|l| l.at.clone()),
        Kind::Dot => y.dot.as_ref().map(|c| c.centre.clone()),
        Kind::Line | Kind::Curve => None,
    }
}

/// An arc's or a dot's radius, or a label's height.
fn size_of(y: &Symbol) -> Option<Expr> {
    match kind_of(y) {
        Kind::Arc => y.arc.as_ref().map(|c| c.radius.clone()),
        Kind::Text => y.text.as_ref().map(|l| l.height.clone()),
        Kind::Dot => y.dot.as_ref().map(|c| c.radius.clone()),
        Kind::Line | Kind::Curve => None,
    }
}

pub fn panel(ctx: &Ctx, i: usize) -> Option<Panel> {
    let y = ctx.family.symbols.get(i)?;
    let kind = kind_of(y);
    let mut constraints = Vec::new();
    if let (Some(centre), Some(size)) = (centre_of(y), size_of(y)) {
        let middle = if kind == Kind::Text { "Middle of the text" } else { "Centre" };
        for (k, axis) in ["X", "Y"].into_iter().enumerate() {
            constraints.push(ctx.number(&format!("{} {axis}", t(middle)), Field::SymbolCentre(k), &centre[k], Holds::Length, None));
        }
        constraints.push(ctx.number(if kind == Kind::Text { "Height" } else { "Radius" }, Field::SymbolRadius, &size, Holds::Length, None));
        if let Some(arc) = &y.arc {
            constraints.push(ctx.number("From (degrees)", Field::SymbolFrom, &arc.from, Holds::Angle, None));
            constraints.push(ctx.number("To (degrees)", Field::SymbolTo, &arc.to, Holds::Angle, None));
        }
        if let Some(label) = &y.text {
            constraints.push(Row::text(Field::SymbolText, "Text", label.value.clone()));
            let at = match label.align {
                Align::Left => 0,
                Align::Center => 1,
                Align::Right => 2,
            };
            let options = vec![t("Left").to_string(), t("Centre").to_string(), t("Right").to_string()];
            constraints.push(Row::choice(Field::SymbolAlign, "Align", Some(at), options));
        }
    } else if kind == Kind::Line {
        constraints.push(Row::text(Field::SymbolPoints, "Points", points_text(&y.line)));
    }
    let mut graphics = vec![ctx.visible(Field::SymbolVisible, y.visible.as_ref())];
    // Drawn in a subcategory a view hides or restyles apart (a door's swing in Doors > Opening), or the category.
    let mut subs: Vec<String> =
        bimcraft_core::graphics::subcategories(ctx.category().graphics_category()).map(|s| s.name.to_string()).collect();
    if let Some(own) = y.subcategory.as_ref().filter(|own| !subs.contains(*own)) {
        subs.push(own.clone());
    }
    if !subs.is_empty() {
        let current = y.subcategory.as_ref().and_then(|own| subs.iter().position(|s| s == own)).map_or(0, |at| at + 1);
        let mut options = vec![t("None").to_string()];
        options.extend(subs.iter().map(|s| t(s).to_string()));
        graphics.push(Row::choice(Field::SymbolSub, "Subcategory", Some(current), options));
    }
    graphics.push(Row::press("Detail Levels", "Edit…", Press::Visibility));
    Some(Panel {
        heading: name(i, y),
        groups: vec![Group::new("Constraints", constraints), Group::new("Graphics", graphics)],
        notes: Vec::new(),
    })
}

/// What symbol `y` holds in an expression `field`.
pub fn expr(y: &Symbol, field: &Field) -> Option<Expr> {
    match field {
        Field::SymbolCentre(k) => centre_of(y)?.get(*k).cloned(),
        Field::SymbolRadius => size_of(y),
        Field::SymbolFrom => y.arc.as_ref().map(|c| c.from.clone()),
        Field::SymbolTo => y.arc.as_ref().map(|c| c.to.clone()),
        Field::SymbolVisible => Some(y.visible.clone().unwrap_or(Expr::Number(1.0))),
        _ => None,
    }
}

/// The `symbol` patch that gives expression `field` of `y` the value `e`; a Visible given a number is a tick, shown or hidden.
pub fn expr_patch(y: &Symbol, field: &Field, e: Expr) -> Result<Value, String> {
    let (held, centre_key, size_key) = match kind_of(y) {
        Kind::Arc => ("arc", "centre", "radius"),
        Kind::Text => ("text", "at", "height"),
        Kind::Dot => ("dot", "centre", "radius"),
        Kind::Line | Kind::Curve => ("", "", ""),
    };
    let fields = match field {
        Field::SymbolCentre(k) => {
            let mut centre = centre_of(y).ok_or_else(stale)?;
            *centre.get_mut(*k).ok_or_else(stale)? = e;
            json!({ held: { centre_key: centre } })
        }
        Field::SymbolRadius if !held.is_empty() => json!({ held: { size_key: num::json(&e) } }),
        Field::SymbolFrom if y.arc.is_some() => json!({"arc": {"from": num::json(&e)}}),
        Field::SymbolTo if y.arc.is_some() => json!({"arc": {"to": num::json(&e)}}),
        Field::SymbolVisible => match &e {
            Expr::Number(x) => json!({"visible": visible_json(*x != 0.0)}),
            _ => json!({"visible": num::json(&e)}),
        },
        _ => return Err(stale()),
    };
    Ok(json!({"symbol": part(y.id, y.guid, fields)?}))
}

/// The patch an edit of a symbol's row makes.
pub fn patch(ctx: &Ctx, i: usize, field: &Field, edit: Edit) -> Result<Value, String> {
    let y = ctx.family.symbols.get(i).ok_or_else(stale)?;
    let set = |fields: Value| -> Result<Value, String> { Ok(json!({"symbol": part(y.id, y.guid, fields)?})) };
    match (field, edit) {
        (Field::SymbolPoints, Edit::Text(s)) => set(json!({"line": points(s)?})),
        (Field::SymbolCentre(_) | Field::SymbolRadius, Edit::Text(s)) => {
            expr_patch(y, field, Expr::Number(num::typed(Holds::Length, s, ctx.units)?))
        }
        (Field::SymbolFrom | Field::SymbolTo, Edit::Text(s)) => expr_patch(y, field, Expr::Number(num::typed(Holds::Angle, s, ctx.units)?)),
        (Field::SymbolText, Edit::Text(s)) if s.chars().count() <= MAX_TYPED => set(json!({"text": {"value": s}})),
        (Field::SymbolText, Edit::Text(_)) => Err(tf("`{}` is too long", &["…"])),
        (Field::SymbolAlign, Edit::Choice(k)) => {
            let align = match k {
                0 => Align::Left,
                1 => Align::Center,
                2 => Align::Right,
                _ => return Err(stale()),
            };
            set(json!({"text": {"align": align}}))
        }
        (Field::SymbolVisible, Edit::Check(on)) => set(json!({"visible": visible_json(on)})),
        (Field::SymbolSub, Edit::Choice(k)) => {
            let mut subs: Vec<String> =
                bimcraft_core::graphics::subcategories(ctx.category().graphics_category()).map(|s| s.name.to_string()).collect();
            if let Some(own) = y.subcategory.as_ref().filter(|own| !subs.contains(*own)) {
                subs.push(own.clone());
            }
            let sub = match k {
                0 => Value::Null,
                k => json!(subs.get(k - 1).ok_or_else(stale)?),
            };
            set(json!({"subcategory": sub}))
        }
        _ => Err(stale()),
    }
}
