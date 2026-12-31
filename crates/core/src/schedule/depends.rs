//! What a schedule's rows read beyond their own elements, and so which of them an edit reaches ([`reached`]). Each field says
//! how far it reads ([`Reach`]); **one not proven to read less reads the whole model**, and any edit of a built element makes
//! every row again: slow, never wrong. A type, a family, a material, a parameter or any other setting of the project changed
//! is told by [`crate::model::Model::same_settings`], before this is asked.

use std::collections::BTreeSet;

use super::belongs::Source;
use super::{From, MULTI, own};
use crate::model::{Element, Id, Level, Model};

/// How far a field reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Reach {
    /// Its element, what that points at, and the project's settings and levels.
    Near,
    /// The room its element stands in too.
    Room,
    /// A wall's solid: the walls near it, the openings in it and what cuts it.
    Wall,
    /// A room's boundary: every wall, column and line that bounds the rooms of its level, and the openings in those walls.
    Storey,
    /// Anything.
    Whole,
}

/// Kinds that nothing built is worked out from: views, what is drawn in them, and the sheets' contents.
const DRAWN: &[&str] = &[
    "annotation",
    "columnschedule",
    "detail",
    "elevation",
    "line",
    "northarrow",
    "panelschedule",
    "planview",
    "rebardetail",
    "region",
    "repeatingdetail",
    crate::revisions::CLOUD,
    "schedule",
    "section",
    "spot",
    "spotcoordinate",
    "table",
    "tag",
    "text",
    "view3d",
    "viewport",
];

/// Kinds whose rows are kept one by one. A row of any other is worked out from more than its element, or its element is one of few.
const KEPT: &[&str] = &[
    "beam",
    "cable",
    "cabletray",
    "column",
    "component",
    "conduit",
    "curb",
    "door",
    "downconductor",
    "duct",
    "footing",
    "groundconductor",
    "pipe",
    "room",
    "stripfooting",
    "structuralcolumn",
    "wall",
    "window",
    "wire",
];

/// How far the fields `names` of a schedule of `cat` read in `m`, of the categories `listed` for a multi-category one.
pub(super) fn reach<'a>(m: &Model, cat: &str, listed: &[String], names: impl Iterator<Item = &'a str>) -> Reach {
    let names: BTreeSet<&str> = names.collect();
    let of = |cat: &str| {
        if !KEPT.contains(&cat) {
            return Reach::Whole;
        }
        names.iter().map(|n| field(m, cat, n)).max().unwrap_or(Reach::Near)
    };
    if cat == MULTI { listed.iter().map(|c| of(c)).max().unwrap_or(Reach::Near) } else { of(cat) }
}

/// Whether field `name` of `cat`, none of its own, is known to read no further than its element ([`Reach::Near`]).
fn near(m: &Model, cat: &str, name: &str) -> bool {
    match name {
        // How high it is over its level: its own heights, its level's, and for a door or a window its wall's, which it points at.
        super::HEAD_HEIGHT | super::FROM_LEVEL => true,
        // A project parameter's value is its element's, or its type's; a family's is worked out from its own parameters.
        // A key table's is its row's, and the tables are the project's settings.
        _ => {
            m.parameters.get(name).is_some_and(|p| p.categories.iter().any(|c| c == cat))
                || crate::type_mark::unset(m, cat, name)
                || crate::window_units::unset(m, cat, name)
                || crate::key_tables::look(m, cat, name).is_some()
                || super::families(m, cat).any(|f| f.parameters.iter().any(|p| p.name == name))
        }
    }
}

/// How far field `name` of an element of `cat` reads.
fn field(m: &Model, cat: &str, name: &str) -> Reach {
    if let Some((source, name)) = super::belongs::split(name)
        && !super::own_field(cat, name)
    {
        return belonging(m, cat, source, name);
    }
    // A unit is its wall's windows that touch.
    if cat == "window" && crate::window_units::is_named(name) {
        return Reach::Whole;
    }
    let from = own(cat).1.iter().chain(own(MULTI).1).find(|(n, _, _)| *n == name).map(|(_, _, from)| from);
    // A window's unit is the windows beside it in its wall.
    if crate::window_units::fields(m, cat).any(|(n, _)| n == name) {
        return Reach::Whole;
    }
    match from {
        None if near(m, cat, name) => Reach::Near,
        None if super::finish(m, cat, name).is_some() => Reach::Storey,
        None => Reach::Whole,
        Some(
            From::Level
            | From::TopLevel
            | From::Count
            | From::Param
            | From::Category
            | From::Material
            | From::MaterialDensity
            | From::MaterialGrade
            | From::Flag(_)
            | From::Placed
            | From::Operation,
        ) => Reach::Near,
        Some(From::FamilyArea(_)) => Reach::Near,
        Some(From::Ref(k)) if matches!(*k, "host" | "host_element" | "supply_from") => Reach::Near,
        // As its own category has it; a wall's and an opening's area with none of its own is their sizes'.
        Some(From::Shared) => own(cat)
            .1
            .iter()
            .find(|(n, _, _)| *n == name)
            .map_or(Reach::Near, |(_, _, from)| if let From::Key(k) = from { key(cat, k) } else { Reach::Whole }),
        Some(From::Key(k) | From::Metres(k)) => key(cat, k),
        Some(_) => Reach::Whole,
    }
}

/// How far `source`'s field `name` of an element of `cat` reads.
fn belonging(m: &Model, cat: &str, source: Source, name: &str) -> Reach {
    let of = |cat: &str| field(m, cat, name) == Reach::Near;
    match source {
        // The project's information is one element: any row may say it, so its change reaches them all ([`reached`]).
        Source::Link => Reach::Near,
        Source::Project => Reach::Near,
        // A level changed reaches every row too.
        Source::Level if matches!(name, "Name" | "Elevation") || of("level") => Reach::Near,
        // Which room it is in, and what that room says of itself.
        Source::Room | Source::FromRoom | Source::ToRoom if of("room") => Reach::Room,
        // The element points at its host. What of the host is measured, its heights where it is attached too, reads further.
        Source::Host if matches!(cat, "door" | "window") => match name {
            "Type" | "Mark" | "Comments" => Reach::Near,
            _ if m.parameters.get(name).is_some_and(|p| p.categories.iter().any(|c| c == "wall")) => Reach::Near,
            _ => Reach::Whole,
        },
        _ => Reach::Whole,
    }
}

/// How far an element of `cat`'s value `key` of its JSON reads.
fn key(cat: &str, key: &str) -> Reach {
    match key {
        // A conduit bent in the run is cut back by the one it meets, which nothing of either names.
        "length" if cat == "conduit" => Reach::Whole,
        "centre_line_length" | "insulation_thickness" | "insulation_material" => Reach::Near,
        // What a wall's layers weigh is of its solid; a section's weight is its length's.
        "weight_kg" if cat == "wall" => Reach::Wall,
        "id" | "type" | "family" | "mark" | "name" | "offset" | "base_offset" | "top_offset" | "system" | "sill" | "width" | "depth"
        | "height" | "length" | "thickness" => Reach::Near,
        "profile" | "section_area_cm2" | "weight_kg_m" | "weight_kg" => Reach::Near,
        "work_plane" | "offset_from_host" | "distribution_system" | "mains" | "slots" => Reach::Near,
        "shared_east" | "shared_north" | "shared_elevation" => Reach::Near,
        "room_number" | "room_name" => Reach::Room,
        "area_m2" | "openings_area_m2" | "volume_m3" if cat == "wall" => Reach::Wall,
        "number" | "unbounded_height" if cat == "room" => Reach::Near,
        "area_m2" | "perimeter_m" | "volume_m3" if cat == "room" => Reach::Storey,
        _ => Reach::Whole,
    }
}

/// Whether element `e`'s row reads past [`Reach::Near`] whatever its fields: a wall or a column attached to a roof or a floor
/// (its heights), a truss under a roof (its shape), an opening filling a curtain wall's cell (its size), a nested instance (its host's values), a run that follows
/// the ground (its heights and its length). Such a row is
/// made again after every edit.
pub(super) fn loose(e: &Element) -> bool {
    match e {
        Element::Wall(w) => w.attach_base.is_some() || w.attach_top.is_some(),
        Element::Door(o) | Element::Window(o) => o.cell.is_some(),
        Element::Nested(_) => true,
        // How many of its run there are, and of how many shapes, is its roof's.
        Element::Truss(t) => t.attach_top.is_some(),
        _ if crate::irrigation::follow::follows(e) => true,
        _ => e.column().is_some_and(|c| c.attach_base.is_some() || c.attach_top.is_some()),
    }
}

/// Whether level `a` became `b` in no more than what its plan shows and how: cropped, a category hidden, cut elsewhere.
fn only_its_plan(a: &Level, b: &Level) -> bool {
    let plan = Level {
        crop: b.crop,
        crop_visible: b.crop_visible,
        annotation_crop: b.annotation_crop,
        graphics: b.graphics.clone(),
        section_box: b.section_box,
        underlay: b.underlay.clone(),
        view_range: b.view_range,
        view_scope_box: b.view_scope_box,
        ..a.clone()
    };
    plan == *b
}

/// The elements whose rows, of fields that read as far as `reach`, may differ between `before` and `m`, whose settings are the
/// same and whose elements `changed` differ; none said when any may.
pub(super) fn reached(m: &Model, before: &Model, reach: Reach, changed: &BTreeSet<Id>) -> Option<BTreeSet<Id>> {
    let mut out = BTreeSet::new();
    if changed.is_empty() {
        return Some(out);
    }
    let lookup = m.lookup();
    let mut built = BTreeSet::new();
    let thickest = m.types.wall.values().map(|t| t.thickness).filter(|t| t.is_finite()).fold(0.0, f64::max);
    for &id in changed {
        let states = [before.elements.get(id), m.elements.get(id)];
        out.insert(id);
        // A pipe, a duct, a tray or a conduit is as long as the fittings at its ends leave it.
        out.extend(
            states
                .iter()
                .flatten()
                .filter_map(|e| if let Element::Component(c) = e { c.fitting.as_ref() } else { None })
                .flat_map(|f| f.joins.iter().flatten().filter_map(|g| m.elements.id(*g))),
        );
        let drawn = states.iter().flatten().all(|e| DRAWN.contains(&e.category()));
        if drawn || matches!(states, [Some(Element::Level(a)), Some(Element::Level(b))] if only_its_plan(a, b)) {
            continue;
        }
        built.insert(id);
        // A level holds up every element on it, by its name and its height.
        if reach == Reach::Whole || states.iter().flatten().any(|e| matches!(e, Element::Level(_) | Element::ProjectInfo(_))) {
            return None;
        }
        // A room is bounded by walls, columns and lines, and holds heights of its own: only what never bounds one is let by.
        if reach == Reach::Room
            && !states.iter().flatten().all(|e| matches!(e, Element::Component(_) | Element::Door(_) | Element::Window(_)))
        {
            return None;
        }
        for (model, state) in [before, m].into_iter().zip(states) {
            if let Some(g) = model.elements.guid(id) {
                out.extend(lookup.referrers(&g));
            }
            let Some(e) = state.filter(|_| reach >= Reach::Wall) else { continue };
            // What it cuts, or stands in.
            out.extend(e.refs().iter().filter_map(|g| m.elements.id(*g)));
            // A wall is cut back where another meets it, within the thickest wall's thickness of its end.
            if let Element::Wall(w) = e {
                let (lo, hi) = crate::walls::heights(model, w);
                out.extend(lookup.walls_near_at(&[(crate::derived::axis_box(w), lo, hi)], 2.0 * thickest + 1.0));
            }
        }
    }
    if reach == Reach::Storey {
        for level in crate::rooms::reached(m, before, &built)? {
            out.extend(lookup.referrers(&level).filter(|id| matches!(m.elements.get(*id), Some(Element::Room(_)))));
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{Reach, reach};
    use crate::engine::Session;

    #[test]
    fn a_field_nothing_says_the_reach_of_reads_the_whole_model() {
        let mut s = Session::new();
        s.execute("parameter", &json!({"name": "Finish", "categories": ["door"]})).unwrap();
        let of = |name: &str| reach(&s.model, "door", &[], [name].into_iter());
        for near in ["Finish", "Comments", "Head Height", "Elevation from Level", "Mark"] {
            assert_eq!(of(near), Reach::Near, "{near}");
        }
        assert_eq!(of("Some New Field"), Reach::Whole);
        // A room's size and its finishes read the walls and the openings round it; its name does not.
        let of = |name: &str| reach(&s.model, "room", &[], [name].into_iter());
        for name in ["Area", "Perimeter", "Volume", "Wall Finish Area", "Floor Finish Area", "Ceiling Finish Area", "Base Length"] {
            assert_eq!(of(name), Reach::Storey, "{name}");
        }
        for name in ["Number", "Name", "Level", "Placed", "Unbounded Height", "Finish Code"] {
            assert_eq!(of(name), if name == "Finish Code" { Reach::Whole } else { Reach::Near }, "{name}");
        }
    }
}
