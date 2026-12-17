//! A reference plane, a reference line or a dimension selected (egui's Properties for them). A plane: Identity Data (its name, typed unless
//! it is a datum) and Other (Defines Origin: where the planes ticked cross is the insertion point the family is placed by). A line and a
//! dimension show what they are, read only: a line's pivot is the dimensions and handles slice's, and a dimension's Label is typed on
//! its Options Bar there. An edit of a plane is one `ref_plane` patch.

use bimcraft_core::ids::Guid;
use serde_json::{Value, json};

use super::num::MAX_TYPED;
use super::{Ctx, Edit, Field, Group, Panel, Row, part, stale, yes_no};
use crate::lang::{t, tf};

pub fn panel(ctx: &Ctx, g: Guid) -> Option<Panel> {
    let p = ctx.family.planes.iter().find(|p| p.guid == g)?;
    let datum = p.datum();
    let name = if datum {
        Row::read("Name", t(&p.name).to_string()).keyed(&Field::PlaneName)
    } else {
        Row::text(Field::PlaneName, "Name", p.name.clone())
    };
    // A datum that defines the origin stays so until another plane takes it; a plane takes it only in a direction it is square to.
    let origin = if datum || p.direction().is_none() {
        Row::read("Defines Origin", yes_no(p.defines_origin)).keyed(&Field::DefinesOrigin)
    } else {
        Row::check(Field::DefinesOrigin, "Defines Origin", p.defines_origin)
    };
    Some(Panel {
        heading: t("Reference Plane").to_string(),
        groups: vec![Group::new("Identity Data", vec![name]), Group::new("Other", vec![origin])],
        notes: Vec::new(),
    })
}

pub fn line_panel(ctx: &Ctx, g: Guid) -> Option<Panel> {
    let at = ctx.family.lines.iter().position(|l| l.guid == g)?;
    let line = ctx.family.lines.get(at)?;
    let point = |p: [f64; 3]| p.iter().map(|x| ctx.units.length(*x)).collect::<Vec<_>>().join(", ");
    Some(Panel {
        heading: tf("Reference Line {}", &[&(at + 1).to_string()]),
        groups: vec![Group::new("Constraints", vec![Row::read("Start", point(line.start)), Row::read("End", point(line.end))])],
        notes: Vec::new(),
    })
}

pub fn dimension_panel(ctx: &Ctx, g: Guid) -> Option<Panel> {
    let d = ctx.family.dimensions.iter().find(|d| d.guid == g)?;
    let label = d.label.clone().unwrap_or_else(|| t("<None>").to_string());
    let rows = vec![Row::read("Label", label), Row::read("Locked", d.locked.len().to_string()), Row::read("EQ", yes_no(d.equal))];
    Some(Panel { heading: t("Dimension").to_string(), groups: vec![Group::new("Constraints", rows)], notes: Vec::new() })
}

/// The patch an edit of a plane's row makes.
pub fn patch(ctx: &Ctx, g: Guid, field: &Field, edit: Edit) -> Result<Value, String> {
    let p = ctx.family.planes.iter().find(|p| p.guid == g).ok_or_else(stale)?;
    if p.datum() {
        return Err(t("A datum is pinned: it can't be changed").to_string());
    }
    let set = |fields: Value| -> Result<Value, String> { Ok(json!({"ref_plane": part(p.id, p.guid, fields)?})) };
    match (field, edit) {
        (Field::PlaneName, Edit::Text(s)) if s.chars().count() <= MAX_TYPED => set(json!({"name": s.trim()})),
        (Field::PlaneName, Edit::Text(_)) => Err(tf("`{}` is too long", &["…"])),
        (Field::DefinesOrigin, Edit::Check(on)) => set(json!({"defines_origin": on})),
        _ => Err(stale()),
    }
}
