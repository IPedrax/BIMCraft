//! The family's own rows, as Revit's Properties show them with nothing selected: Identity Data (the name, the category) and Other, the
//! options Family Category and Parameters lists (egui's `options.rs`). An edit is one `family` patch: a `rename`, or `options` merged
//! over what the family has, so the document's history takes it as it takes every other change.

use bimcraft_core::family::{Expr, Kind as Holds};
use serde_json::{Value, json};

use super::num::{self, MAX_TYPED};
use super::{Ctx, Edit, Field, Group, Panel, Row, stale};
use crate::family::FamilyDoc;
use crate::family::category::label;
use crate::lang::{t, tf};

/// Where Room Calculation Point starts when it is turned on: the insertion point, raised 300 mm so it is seen apart from it in the
/// family's views.
pub const ROOM_POINT_START: [f64; 3] = [0.0, 0.0, 300.0];

pub fn panel(ctx: &Ctx, doc: &FamilyDoc) -> Panel {
    let f = ctx.family;
    let category = t(label(f.category)).to_string();
    let identity = vec![Row::text(Field::Name, "Family name", doc.name()), Row::read("Category", category.clone())];
    let mut other = Vec::new();
    // A door's or a window's family can't be work plane-based, though one a file made so can still be turned off.
    if !f.category.hosted() || f.work_plane_based {
        other.push(Row::check(Field::WorkPlaneBased, "Work Plane-Based", f.work_plane_based));
    } else {
        other.push(Row::read("Work Plane-Based", super::yes_no(false)).keyed(&Field::WorkPlaneBased));
    }
    other.push(Row::check(Field::AlwaysVertical, "Always Vertical", f.always_vertical));
    other.push(Row::check(Field::CutWithVoids, "Cut with Voids When Loaded", f.cut_with_voids_when_loaded));
    other.push(Row::check(Field::Shared, "Shared", f.shared));
    other.push(Row::check(Field::RoomPoint, "Room Calculation Point", f.room_calculation_point.is_some()));
    if let Some(point) = &f.room_calculation_point {
        for (k, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
            let label = format!("{} {axis}", t("Room Calculation Point"));
            // A formula a file or the `family` command gave it is shown, not typed over.
            match &point[k] {
                Expr::Number(x) => other.push(Row::text(Field::Room(k), &label, ctx.units.length(*x))),
                Expr::Formula(formula) => other.push(Row::read(&label, formula.clone()).keyed(&Field::Room(k))),
            }
        }
    }
    // Enable Cutting in Views: the tick is the family's own once By Category is off; while the category's rule decides, it shows that rule.
    let own = f.cut_in_views.is_some();
    let cut = f.cut_in_views.unwrap_or_else(|| f.category.cut());
    other.push(if own {
        Row::check(Field::CutInViews, "Enable Cutting in Views", cut)
    } else {
        Row::read("Enable Cutting in Views", super::yes_no(cut)).keyed(&Field::CutInViews)
    });
    other.push(Row::check(Field::ByCategory, "By Category", !own));
    let (number, title) = f.omniclass.as_ref().map(|o| (o.number.clone(), o.title.clone())).unwrap_or_default();
    other.push(Row::text(Field::OmniNumber, "OmniClass Number", number));
    other.push(Row::text(Field::OmniTitle, "OmniClass Title", title));
    other.push(Row::text(Field::DefaultElevation, "Default Elevation", ctx.units.length(f.default_elevation)));
    Panel {
        heading: tf("Family: {}", &[&category]),
        groups: vec![Group::new("Identity Data", identity), Group::new("Other", other)],
        notes: Vec::new(),
    }
}

/// The patch an edit of a family's own row makes.
pub fn patch(ctx: &Ctx, field: &Field, edit: Edit) -> Result<Value, String> {
    let f = ctx.family;
    let options = |fields: Value| -> Result<Value, String> { Ok(json!({"options": fields})) };
    if let Edit::Text(s) = edit
        && s.chars().count() > MAX_TYPED
    {
        return Err(tf("`{}` is too long", &["…"]));
    }
    match (field, edit) {
        (Field::Name, Edit::Text(s)) => match s.trim() {
            "" => Err(t("A family needs a name").to_string()),
            name => Ok(json!({"rename": name})),
        },
        (Field::WorkPlaneBased, Edit::Check(on)) => options(json!({"work_plane_based": on})),
        (Field::AlwaysVertical, Edit::Check(on)) => options(json!({"always_vertical": on})),
        (Field::CutWithVoids, Edit::Check(on)) => options(json!({"cut_with_voids_when_loaded": on})),
        (Field::Shared, Edit::Check(on)) => options(json!({"shared": on})),
        (Field::RoomPoint, Edit::Check(on)) => options(json!({"room_calculation_point": on.then_some(ROOM_POINT_START)})),
        (Field::Room(k), Edit::Text(s)) => {
            let mut point = f.room_calculation_point.clone().ok_or_else(stale)?;
            *point.get_mut(*k).ok_or_else(stale)? = Expr::Number(num::typed(Holds::Length, s, ctx.units)?);
            options(json!({"room_calculation_point": point}))
        }
        (Field::CutInViews, Edit::Check(on)) => options(json!({"cut_in_views": on})),
        // By Category on: the category's rule decides again. Off: the family's own, as the rule has it now.
        (Field::ByCategory, Edit::Check(by)) => {
            let rule = if by { Value::Null } else { json!(f.category.cut()) };
            options(json!({"cut_in_views": rule}))
        }
        (Field::OmniNumber | Field::OmniTitle, Edit::Text(s)) => {
            let (mut number, mut title) = f.omniclass.as_ref().map(|o| (o.number.clone(), o.title.clone())).unwrap_or_default();
            if *field == Field::OmniNumber {
                number = s.trim().to_string();
            } else {
                title = s.trim().to_string();
            }
            // Both blank is none; either typed, they are one, which the family's check then reads.
            let classified = !number.is_empty() || !title.is_empty();
            options(json!({"omniclass": classified.then(|| json!({"number": number, "title": title}))}))
        }
        (Field::DefaultElevation, Edit::Text(s)) => options(json!({"default_elevation": num::typed(Holds::Length, s, ctx.units)?})),
        _ => Err(stale()),
    }
}
