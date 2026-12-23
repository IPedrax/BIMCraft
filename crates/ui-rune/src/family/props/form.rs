//! A form selected, as Revit shows an Extrusion in Properties (egui's `editor/extrusion.rs`): Constraints (Extrusion End and Start, each with
//! "=", and the Work Plane it is drawn on, read only; a revolve's angles, a blend's two ends; a sweep's path and profiles, which its sketch
//! draws; the Depth the Options Bar types in egui), Graphics (Visible with "=", Visibility/Graphics Overrides), Materials and Finishes
//! (Material with "=") and Identity Data (Solid/Void, and what a door's or a window's void cuts). An edit is one `form` patch.

use bimcraft_core::family::forms::FormKind;
use bimcraft_core::family::{Cuts, Expr, Extent, Form, Kind as Holds, PlaneRef, Planes, Val};
use serde_json::{Value, json};

use super::num::{self, worth};
use super::{Ctx, Edit, Field, Group, Panel, Press, Row, part, stale, visible_json};
use crate::lang::{t, tf};

/// What it says it is, for its heading and the browser: a mesh, a form made by code, a blend, a sweep, a swept blend, a revolve or a
/// revolved circle, an extrusion or a cylinder, and a void says so.
pub fn describe(f: &Form) -> String {
    let what = match f.kind() {
        _ if !f.mesh.is_empty() => t("Mesh"),
        FormKind::Code => t("Model by Code"),
        FormKind::Blend => t("Blend"),
        FormKind::Sweep => t("Sweep"),
        FormKind::SweptBlend => t("Swept Blend"),
        FormKind::Revolve if f.circle().is_some() => t("Revolved Circle"),
        FormKind::Revolve => t("Revolve"),
        FormKind::Extrusion if f.circle().is_some() => t("Cylinder"),
        FormKind::Extrusion => t("Extrusion"),
    };
    if f.void { format!("{what} ({})", t("void")) } else { what.to_string() }
}

/// What its Mode panel's Edit tool is called, as Revit names it.
pub fn edit_label(kind: FormKind) -> &'static str {
    match kind {
        FormKind::Revolve => "Edit Revolve",
        FormKind::Blend => "Edit Blend",
        FormKind::Sweep => "Edit Sweep",
        FormKind::SweptBlend => "Edit Swept Blend",
        FormKind::Extrusion => "Edit Extrusion",
        FormKind::Code => "Edit Code",
    }
}

/// The name Properties' Work Plane gives the plane a form is drawn on, as Placement Plane lists it.
pub fn host_label(ctx: &Ctx, host: &PlaneRef) -> String {
    let planes = Planes { planes: &ctx.family.planes, lines: &ctx.family.lines };
    match planes.listed().into_iter().find(|(p, _)| p == host) {
        Some((_, label)) => t(&label).to_string(),
        // An unnamed plane of the family's own, which Revit does not list either.
        None => t("Reference Plane").to_string(),
    }
}

/// What form `i`'s start and end are, where the type previewed's dimensions set them.
fn driven_ends(ctx: &Ctx, i: usize) -> [Option<f64>; 2] {
    let family = ctx.family;
    if !family.constrained() {
        return [None; 2];
    }
    let Ok(solved) = family.solve(&ctx.values) else { return [None; 2] };
    let at = |e: Extent| solved.ends.iter().find(|(k, x, _)| *k == i && *x == e).map(|(_, _, v)| *v);
    [at(Extent::Start), at(Extent::End)]
}

/// Depth: its End less its Start. Typed, Start stays and End moves; with End tied to a parameter, worked out by a formula or set by a
/// dimension, it is shown and takes no typing.
fn depth(ctx: &Ctx, f: &Form, driven: [Option<f64>; 2]) -> Row {
    let from = driven[0].or_else(|| worth(&f.from, &ctx.values));
    let to = driven[1].or_else(|| worth(&f.to, &ctx.values));
    let shown = from.zip(to).map_or_else(|| "?".to_string(), |(a, b)| ctx.units.length(b - a));
    if matches!(f.to, Expr::Number(_)) && from.is_some() && driven.iter().all(Option::is_none) {
        Row::text(Field::FormDepth, "Depth", shown)
    } else {
        Row::read("Depth", shown).keyed(&Field::FormDepth)
    }
}

pub fn panel(ctx: &Ctx, i: usize) -> Option<Panel> {
    let f = ctx.family.forms.get(i)?;
    let kind = f.kind();
    let mut constraints = Vec::new();
    if !f.mesh.is_empty() {
        constraints.push(Row::read("Mesh", tf("{} triangles, from a file", &[&f.mesh.len().to_string()])));
    } else if kind == FormKind::Code {
        // Its code makes it and says where it stands: no ends, no sketch and no work plane to edit (the desktop's code window edits it).
        constraints.push(Row::read("Model by Code", tf("{} lines of code", &[&f.code.lines().count().to_string()])));
    } else {
        if kind.swept() {
            // A sweep has no ends of its own: its path says where it goes, and its profiles what it sweeps, each a sketch.
            let lines = |n: usize| tf("Sketch, {} lines and arcs", &[&n.to_string()]);
            let (first, second) = f.sweep.as_ref().map_or((0, 0), |s| (s.profile.len(), s.end.len()));
            constraints.push(Row::read("Path", lines(f.sketch.len())));
            if kind == FormKind::SweptBlend {
                constraints.push(Row::read("Profile 1", lines(first)));
                constraints.push(Row::read("Profile 2", lines(second)));
            } else {
                constraints.push(Row::read("Profile", lines(first)));
            }
        } else {
            let driven = driven_ends(ctx, i);
            let (end, start, holds) = match kind {
                FormKind::Revolve => ("End Angle", "Start Angle", Holds::Angle),
                FormKind::Blend => ("Second End", "First End", Holds::Length),
                _ => ("Extrusion End", "Extrusion Start", Holds::Length),
            };
            constraints.push(ctx.number(end, Field::FormTo, &f.to, holds, driven[1]));
            constraints.push(ctx.number(start, Field::FormFrom, &f.from, holds, driven[0]));
            if matches!(kind, FormKind::Extrusion | FormKind::Blend) {
                constraints.push(depth(ctx, f, driven));
            }
        }
        constraints.push(Row::read("Work Plane", host_label(ctx, &f.host)));
    }
    let graphics =
        vec![ctx.visible(Field::FormVisible, f.visible.as_ref()), Row::press("Visibility/Graphics Overrides", "Edit…", Press::Visibility)];
    let tied = !f.material.is_empty() && ctx.is_param(&f.material, Holds::Material);
    let material = if tied {
        let value = match ctx.values.get(f.material.trim()) {
            Some(Val::Text(m)) => m.clone(),
            _ => String::new(),
        };
        Row::read("Material", value)
    } else {
        let mut options = vec![t("(none)").to_string()];
        options.extend(ctx.materials.iter().cloned());
        let current = match ctx.materials.iter().position(|m| *m == f.material) {
            _ if f.material.is_empty() => 0,
            Some(at) => at + 1,
            // A name the project has no material of: still what the form is made of.
            None => {
                options.push(f.material.clone());
                options.len() - 1
            }
        };
        Row::choice(Field::FormMaterial, "Material", Some(current), options)
    };
    let mut identity =
        vec![Row::choice(Field::FormSolid, "Solid/Void", Some(usize::from(f.void)), vec![t("Solid").to_string(), t("Void").to_string()])];
    // What a door's or a window's void cuts: the forms listed before it and the wall, the wall alone, or the forms alone.
    if f.void && ctx.category().hosted() {
        let now = match f.cuts() {
            Cuts::Both => 0,
            Cuts::Host => 1,
            Cuts::Forms => 2,
        };
        let options = vec![t("Forms and Host").to_string(), t("Host").to_string(), t("Forms").to_string()];
        identity.push(Row::choice(Field::FormCuts, "Cuts", Some(now), options));
    }
    Some(Panel {
        heading: describe(f),
        groups: vec![
            Group::new("Constraints", constraints),
            Group::new("Graphics", graphics),
            Group::new("Materials and Finishes", vec![material.tied(Field::FormMaterial, Holds::Material, tied)]),
            Group::new("Identity Data", identity),
        ],
        notes: Vec::new(),
    })
}

/// What form `f` holds in an expression `field`.
pub fn expr(f: &Form, field: &Field) -> Option<Expr> {
    match field {
        Field::FormFrom => Some(f.from.clone()),
        Field::FormTo => Some(f.to.clone()),
        // Shown is what a form is unless it says otherwise.
        Field::FormVisible => Some(f.visible.clone().unwrap_or(Expr::Number(1.0))),
        _ => None,
    }
}

/// The `form` patch that gives expression `field` of `f` the value `e`; a Visible given a number is a tick, shown or hidden.
pub fn expr_patch(f: &Form, field: &Field, e: Expr) -> Result<Value, String> {
    let fields = match (field, &e) {
        (Field::FormFrom, _) => json!({"from": num::json(&e)}),
        (Field::FormTo, _) => json!({"to": num::json(&e)}),
        (Field::FormVisible, Expr::Number(x)) => json!({"visible": visible_json(*x != 0.0)}),
        (Field::FormVisible, _) => json!({"visible": num::json(&e)}),
        _ => return Err(stale()),
    };
    Ok(json!({"form": part(f.id, f.guid, fields)?}))
}

/// The patch an edit of a form's row makes.
pub fn patch(ctx: &Ctx, i: usize, field: &Field, edit: Edit) -> Result<Value, String> {
    let f = ctx.family.forms.get(i).ok_or_else(stale)?;
    let set = |fields: Value| -> Result<Value, String> { Ok(json!({"form": part(f.id, f.guid, fields)?})) };
    match (field, edit) {
        (Field::FormFrom | Field::FormTo, Edit::Text(s)) => {
            let holds = if f.kind() == FormKind::Revolve { Holds::Angle } else { Holds::Length };
            expr_patch(f, field, Expr::Number(num::typed(holds, s, ctx.units)?))
        }
        (Field::FormDepth, Edit::Text(s)) => {
            let from = worth(&f.from, &ctx.values).ok_or_else(|| t("Its start is not a number").to_string())?;
            let depth = num::typed(Holds::Length, s, ctx.units)?;
            expr_patch(f, &Field::FormTo, Expr::Number(from + depth))
        }
        (Field::FormVisible, Edit::Check(on)) => set(json!({"visible": visible_json(on)})),
        (Field::FormMaterial, Edit::Choice(k)) => {
            let name = if k == 0 { "" } else { ctx.materials.get(k - 1).map(String::as_str).ok_or_else(stale)? };
            set(json!({"material": name}))
        }
        (Field::FormSolid, Edit::Choice(k)) => set(json!({"void": k == 1, "cuts": Value::Null})),
        (Field::FormCuts, Edit::Choice(k)) => {
            let cuts = match k {
                0 => Value::Null,
                1 => json!(Cuts::Host),
                2 => json!(Cuts::Forms),
                _ => return Err(stale()),
            };
            set(json!({"cuts": cuts}))
        }
        _ => Err(stale()),
    }
}
